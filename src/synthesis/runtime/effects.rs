mod processing;
mod analysis;
mod live;
mod failure;
pub(super) use processing::tail as export_tail;
use super::{Runtime,mixer};
use crate::synthesis::{audio::{AudioLayer,RenderedAudio},effects::{Configuration,voice::VoiceProcessor},
    plan::{OwnerId,RunEpoch},runtime::mixer::live::spans::ReadySpans, audio::ChannelLayout};
use std::{collections::BTreeMap,ops::Range,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc}};

#[derive(Clone,PartialEq,Eq)]
struct Source {epoch:RunEpoch,range:Range<usize>,layout:ChannelLayout}
struct Input {spec:Source,ready:ReadySpans,completed:Option<Arc<RenderedAudio>>,failed:bool}
struct Track {
    configuration:Configuration,sources:BTreeMap<OwnerId,Source>,range:Range<usize>,cursor:usize,
    processor:Option<VoiceProcessor>,parts:Vec<AudioLayer>,gains:[f32;2],error:Option<String>,
    analysis: crate::synthesis::effects::analysis::Timeline,
    live: crate::synthesis::audio::effects::VoiceEffects,
    input_dirty: bool,
}
enum Event {Audio(Arc<RenderedAudio>,crate::synthesis::effects::analysis::Analysis),Done(Box<VoiceProcessor>,usize),Failed(String)}
struct Job {track:u64,cancel:Arc<AtomicBool>,events:mpsc::Receiver<Event>}
impl Drop for Job {fn drop(&mut self){self.cancel.store(true,Ordering::Release);}}
#[derive(Default)]
pub(super) struct Effects {tracks:BTreeMap<u64,Track>,inputs:BTreeMap<OwnerId,Input>,job:Option<Job>}
impl Effects {
    pub fn forget_sources(&mut self, ids:impl Iterator<Item=OwnerId>) {
        let ids=ids.collect::<std::collections::BTreeSet<_>>();
        self.inputs.retain(|id,_|!ids.contains(id));
        self.tracks.retain(|_,track|!track.sources.keys().any(|id|ids.contains(id)));
        if self.job.as_ref().is_some_and(|job|!self.tracks.contains_key(&job.track)){self.job=None;}
    }
    pub fn retry(&mut self) {
        self.tracks.retain(|_,track|track.error.is_none());
        if self.job.as_ref().is_some_and(|job|!self.tracks.contains_key(&job.track)){self.job=None;}
    }
    pub fn busy(&self)->bool {self.tracks.values().any(|t|t.cursor<t.range.end&&t.error.is_none())}
    pub fn ready(&self)->bool {self.tracks.values().all(|t|t.cursor==t.range.end&&t.error.is_none())}
    pub fn contains(&self,id:u64)->bool {self.tracks.contains_key(&id)}
    pub fn source(&mut self,id:OwnerId,epoch:RunEpoch,pcm:Option<&Arc<RenderedAudio>>,start:Option<i64>,complete:bool) {
        let Some(input)=self.inputs.get_mut(&id).filter(|i|i.spec.epoch==epoch)else{return};
        let restarting = input.failed && (pcm.is_some() || start.is_some());
        if restarting {
            input.ready = ReadySpans::default();
            input.completed = None;
            input.failed = false;
        }
        if complete && pcm.is_some_and(|p|input.completed.as_ref().is_some_and(|old|Arc::ptr_eq(old,p))){return;}
        if let Some(begin)=start {
            let stop=(begin.max(0)as usize).clamp(input.spec.range.start,input.spec.range.end);
            input.ready.insert_silence(input.spec.range.start..stop);
        }
        if complete {input.ready.insert_silence(input.spec.range.clone());}
        if let Some(pcm)=pcm {let _=input.ready.insert_audio(Arc::clone(pcm),&input.spec.range);}
        if complete {input.completed=pcm.cloned();}
        if restarting {
            self.restart_tracks_for_source(id);
        }
        for track in self.tracks.values_mut().filter(|track| track.sources.contains_key(&id)) {
            track.input_dirty = true;
        }
    }
    pub fn layers(&self)->impl Iterator<Item=AudioLayer>+'_ {self.tracks.values().flat_map(|t|t.parts.iter().cloned())}
    pub fn error(&self)->Option<&str>{self.tracks.values().find_map(|t|t.error.as_deref())}
}

impl Runtime {
    pub fn track_effect_progress(&self)->impl Iterator<Item=(u64,usize,bool)>+'_ {
        self.effects.tracks.iter().map(|(&id,t)|
            (id,t.parts.iter().map(|p|p.audio.frames()).sum(),t.cursor==t.range.end&&t.error.is_none()))
    }
    pub(super) fn sync_effects(&mut self) {
        let plan=self.planner.plan();let mut specifications=BTreeMap::<u64,(Configuration,BTreeMap<OwnerId,Source>,[f32;2])>::new();
        for (&id,request) in &plan.requests {
            if !self.routes.contains_key(&id.reference()) { continue; }
            let Some(out)=plan.output_controls.get(&id)else{continue};
            if out.reference_muted||out.rocoflex||!mixer::has_effects(&out.mixer){continue;}
            let Some(gains)=mixer::morph_gains(&out.mixer,&self.solo_tracks)else{continue};
            let configuration=Configuration::read(&out.mixer["fxParams"]).expect("validated mixer");
            let Ok(range)=mixer::morph_range(request.coverage)else{continue};
            if range.is_empty(){continue;}
            let stereo = crate::synthesis::unison::UnisonSettings::from_input(&request.input.voice)
                .is_ok_and(|settings| settings.requires_members());
            let layout = if stereo { ChannelLayout::Stereo } else { ChannelLayout::Mono };
            let source=Source {epoch:request.epoch,range,layout};
            let input=self.effects.inputs.entry(id).or_insert_with(||Input {spec:source.clone(),ready:ReadySpans::default(),completed:None,failed:false});
            if input.spec!=source {*input=Input {spec:source.clone(),ready:ReadySpans::default(),completed:None,failed:false};}
            specifications.entry(out.track_id).or_insert_with(||(configuration,BTreeMap::new(),gains)).1.insert(id,source);
        }
        self.effects.inputs.retain(|id,_|specifications.values().any(|(_,sources,_)|sources.contains_key(id)));
        self.effects.tracks.retain(|id,_|specifications.contains_key(id));
        for (id,(configuration,sources,mut gains)) in specifications {
            let layout = if sources.values().any(|source| source.layout == ChannelLayout::Stereo) {
                ChannelLayout::Stereo
            } else {
                ChannelLayout::Mono
            };
            if layout == ChannelLayout::Stereo {
                let owner = sources.keys().next().expect("effect track has sources");
                gains = mixer::export_gains(&plan.output_controls[owner].mixer, layout, false)
                    .expect("validated mixer");
            }
            let same=self.effects.tracks.get(&id).is_some_and(|t|t.configuration==configuration&&t.sources==sources);
            if same {
                let track=self.effects.tracks.get_mut(&id).unwrap();track.gains=gains;track.live.gains=gains;
                for part in &mut track.parts {part.gains=gains;}
                continue;
            }
            if self.effects.job.as_ref().is_some_and(|j|j.track==id){self.effects.job=None;}
            let first=sources.values().map(|s|s.range.start).min().unwrap();
            let last=sources.values().map(|s|s.range.end).max().unwrap();
            let tail=processing::tail(&configuration);
            let range=first..last.saturating_add(tail);
            let mut live = if let Some(track) = self.effects.tracks.get(&id).filter(|track| track.sources == sources) {
                track.live.configure(&configuration);
                let mut live = track.live.clone();
                live.gains = gains;
                live
            } else {
                crate::synthesis::audio::effects::VoiceEffects::new(
                    id, configuration.clone(), self.effects.live_input(&sources, range.end), gains,
                )
            };
            live.pan_layout = layout;
            // Effect edits replace processed audio, but do not erase the measured graph history.
            let analysis = self.effects.tracks.get_mut(&id)
                .filter(|track| track.sources == sources)
                .map(|track| std::mem::take(&mut track.analysis))
                .unwrap_or_default();
            self.effects.tracks.insert(id,Track {processor:Some(VoiceProcessor::new(&configuration)),configuration,sources,range,cursor:first,parts:Vec::new(),gains,error:None,analysis,live,input_dirty:true});
        }
        if self.effects.job.as_ref().is_some_and(|j|!self.effects.tracks.contains_key(&j.track)){self.effects.job=None;}
        for owner in &self.export_owners {
            if let Some(request)=plan.requests.get(&owner.owner){self.effects.source(owner.owner,request.epoch,Some(&owner.audio),None,true);}
        }
    }

    pub(super) fn update_effects(&mut self) {
        for (id, _) in &self.failures {
            self.effects.fail_source(*id);
        }
        if self.effects.job.as_ref().is_some_and(|j|self.effects.tracks[&j.track].error.is_some()){self.effects.job=None;}
        self.effects.poll(&self.repaint);
        if let Some(error)=self.effects.error(){self.error=Some(error.to_owned());}
    }
}
