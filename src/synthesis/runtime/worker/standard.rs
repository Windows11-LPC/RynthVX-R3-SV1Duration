use std::{sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{Receiver,RecvTimeoutError}},time::{Instant,Duration}};
use super::{Command,Event,state::WorkState,visuals::{self,DiskLookup}};
use crate::synthesis::{disk_cache,voice::VoiceInventory,runtime::{VoiceState,events::Events,control::Control},render_cache::Completion,rendered::PhonemeSnapshot,execution,engine::standard::StandardRenderer};

pub(super) fn run(mut inventory:VoiceInventory,commands:Receiver<Command>,events:Events,alive:Arc<AtomicBool>,control:Arc<Control>,started:Instant) {
    let descriptor=inventory.standard.as_ref().expect("STD inventory").clone();
    inventory.cache_identity = crate::synthesis::voice::cache_identity::standard(&descriptor).ok();
    let voice_tag = inventory.cache_identity.as_ref().map(|identity| {
        format!("std:{}:{}:{}:{}", descriptor.database_id, descriptor.configuration.name, descriptor.configuration.version, identity)
    });
    if !alive.load(Ordering::Acquire) { return; }
    let mut renderer=match StandardRenderer::from_voice(descriptor) {Ok(renderer)=>renderer,Err(error)=>{let _=events.send(Event::Voice {state:VoiceState::Failed(error.to_string()),elapsed:started.elapsed()});return;}};
    if !alive.load(Ordering::Acquire) { return; }
    if events.send(Event::Voice {state:VoiceState::Loaded(Box::new(inventory)),elapsed:started.elapsed()}).is_err(){return;}
    let _=events.send(Event::Ready);
    let mut state=WorkState::new();
    while alive.load(Ordering::Acquire) {
        state.drain(&commands);state.cache.reuse_queued();state.publish(&events);
        let Some((owner,_))=state.next_work()else{
            match commands.recv_timeout(Duration::from_millis(100)){Ok(command)=>state.apply(command),Err(RecvTimeoutError::Timeout)=>{},Err(RecvTimeoutError::Disconnected)=>break}
            continue;
        };
        let Some(job)=state.cache.take_owner(owner)else{continue;};
        events.diagnostics.begin(owner, &job.request.input);
        let _active=control.register(&job,state.reset_generation);
        let disk_key = match visuals::try_load_disk_cache(&mut state, &events, &job, voice_tag.as_deref()) {
            DiskLookup::FullHit => {
                events.diagnostics.finished(owner, None);
                state.publish(&events);
                continue;
            }
            DiskLookup::Continue(key) => key.or_else(|| disk_cache::vocal::cache_key(voice_tag.as_deref(), &job.request.input)),
        };
        let _=events.send(Event::Progress {revision:state.revision,owner,stage:crate::i18n::t("Synthesizing voice").into()});
        let zero = job.request.input.experiments.settings.zero_gru_weights;
        let rendered=execution::render_scope(job.cancellation(),zero,||{
            execution::checkpoint()?;
            let mut emit=|event| {
                state.drain(&commands);
                execution::checkpoint()?;
                use crate::synthesis::engine::standard::StreamEvent as E;
                let mirrors=super::state::equivalent_owners(&state.cache,owner);
                match event {
                    E::Stage(stage)=>{let _=events.send(Event::Progress {revision:state.revision,owner,stage:stage.label().into()});},
                    E::Prepared {phones,model}=>{
                        super::publication::morph_input(&state.plan,&events,state.revision,&mirrors,None,Some(model.start));
                        if let Some(live)=&mut state.live {for &mirror in &mirrors {
                            live.prepared(mirror,model.clone()).map_err(crate::synthesis::voice::VoiceError::new)?;
                        }}
                        let input=&job.request.input;
                        let rate=f64::from(input.sample_rate);
                        if rate>0.0 {
                            let start=input.tempo.position_at(model.start as f64/rate).0;
                            let end=input.tempo.position_at(model.end as f64/rate).0;
                            let bounds=input.publication_range();
                            let silence_patches:Vec<_>=[bounds.start..start,end..bounds.end].into_iter().filter_map(|span| {
                                let clipped=span.start.max(bounds.start)..span.end.min(bounds.end);
                                (clipped.start<clipped.end).then_some(clipped)
                            }).flat_map(|clipped| {
                                mirrors.iter().map(move |&mirror|(mirror,crate::synthesis::rendered::VisualPatch {
                                    input:Arc::clone(input),range:clipped.clone(),data:None,highlight:false,audio_ready:true,
                                }))
                            }).collect();
                            if !silence_patches.is_empty() {
                                let _=events.send(Event::VisualPatches {revision:state.revision,patches:silence_patches});
                            }
                        }
                        for &mirror in &mirrors {let _=events.send(Event::Phonemes {revision:state.revision,owner:mirror,
                            snapshot:PhonemeSnapshot {input:Arc::clone(&job.request.input),phones:phones.clone()}});}
                    },
                    E::Audio {audio,visuals}=>{
                        super::publication::morph_input(&state.plan,&events,state.revision,&mirrors,Some(Arc::clone(&audio)),None);
                        if let Some(live)=&mut state.live {live.publish_for(&mirrors,Arc::clone(&audio)).map_err(crate::synthesis::voice::VoiceError::new)?;}
                        let input=&job.request.input;
                        let range=input.tempo.position_at(audio.start_seconds()).0..input.tempo.position_at(audio.end_seconds()).0;
                        let patches=mirrors.iter().map(|&mirror|(mirror,crate::synthesis::rendered::VisualPatch {
                            input:Arc::clone(input),range:range.clone(),data:Some(Arc::clone(&visuals)),highlight:true,audio_ready:true,
                        })).collect();
                        let _=events.send(Event::VisualPatches {revision:state.revision,patches});
                    },
                }
                Ok(())
            };
            renderer.render_stream(&job.request.input,job.cancellation_flag(),&mut emit)
        });
        state.drain(&commands);
        if !job.is_cancelled() {
            events.diagnostics.finished(owner, rendered.as_ref().err().map(|error| error.to_string()).as_deref());
            if let Ok(clip) = &rendered {
                visuals::persist_disk_cache(disk_key, &job.request.input, clip);
            }
            let phones=rendered.as_ref().ok().map(|clip|clip.visuals.phonemes.clone());
            match state.cache.finish(&job,rendered.map_err(|error|error.to_string())) {
                Completion::Published=>{if let Some(phones)=phones {
                    let _=events.send(Event::Phonemes {revision:state.revision,owner,snapshot:PhonemeSnapshot {input:Arc::clone(&job.request.input),phones}});
                }},
                Completion::Failed(error)=>{state.rebuild_source=true;let _=events.send(Event::Error {revision:Some(state.revision),error:crate::lformat!("Note group synthesis failed: {error}")});},
                Completion::Discarded=>{},
            }
        }
        if job.is_cancelled() {state.rebuild_source=true;events.diagnostics.cancelled(owner);}
        state.publish(&events);
    }
}
