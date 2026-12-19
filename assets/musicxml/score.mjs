import { attribute, child, document, elements, number, text } from "./xml.mjs";
import { applyExpression, direction, dynamic, dynamics, noteArticulations } from "./expression.mjs";

const TICKS = 480;
const STEPS = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };

function parts(root) {
  const names = new Map(elements(child(root, "part-list"), "score-part")
    .map(part => [attribute(part, "id"), text(part, "part-name")]));
  if (root.localName === "score-partwise") {
    return elements(root, "part").map(part => ({
      name: names.get(attribute(part, "id")) || attribute(part, "id"),
      measures: elements(part, "measure"),
    }));
  }
  if (root.localName === "score-timewise") {
    return Array.from(names, ([id, name]) => ({ name,
      measures: elements(root, "measure").map(measure => ({
        content: elements(measure, "part").find(part => attribute(part, "id") === id),
        implicit: attribute(measure, "implicit") === "yes",
      })),
    }));
  }
  throw Error("Expected a MusicXML score-partwise or score-timewise document");
}

function attributes(node, state, measure, signatures) {
  if (child(node, "divisions")) {
    state.divisions = number(text(node, "divisions"));
    if (state.divisions <= 0) throw Error("MusicXML divisions must be positive");
  }
  const time = child(node, "time");
  if (time && !child(time, "senza-misura")) {
    const beats = elements(time, "beats");
    const units = elements(time, "beat-type");
    if (beats.length !== units.length || !beats.length) throw Error("Invalid MusicXML time signature");
    const values = beats.map((beat, index) => ({
      beats: beat.textContent.trim().split("+").reduce((sum, value) => sum + number(value), 0),
      unit: number(units[index].textContent),
    }));
    if (values.some(value => value.beats <= 0 || value.unit <= 0)) throw Error("Invalid MusicXML time signature");
    const denominator = Math.max(...values.map(value => value.unit));
    const numerator = values.reduce((sum, value) => sum + value.beats * denominator / value.unit, 0);
    state.measureLength = numerator / denominator * 4 * TICKS;
    signatures.push({ measurePosition: measure, numerator, denominator });
  }
  for (const transpose of elements(node, "transpose")) {
    const staff = attribute(transpose, "number");
    const value = number(text(transpose, "chromatic")) + 12 * number(text(transpose, "octave-change"));
    if (!staff) state.transpose.clear();
    state.transpose.set(staff, value);
  }
}

function readNote(node, state, tickOn) {
  const pitch = child(node, "pitch");
  if (!pitch) return null;
  const staff = text(node, "staff") || "1";
  const step = STEPS[text(pitch, "step")];
  if (step === undefined) throw Error("Invalid MusicXML pitch step");
  const value = (number(text(pitch, "octave")) + 1) * 12 + step
    + number(text(pitch, "alter")) + (state.transpose.get(staff) ?? state.transpose.get("") ?? 0);
  const lyric = elements(node, "lyric").find(lyric => elements(lyric, "text").length);
  const syllables = elements(lyric).filter(element => ["text", "elision"].includes(element.localName));
  const notations = elements(node, "notations");
  const ties = [...elements(node, "tie"), ...notations.flatMap(mark => elements(mark, "tied"))];
  const note = { key: Math.round(value), detune: (value - Math.round(value)) * 100,
    tickOn, tickOff: tickOn + number(text(node, "duration")) * TICKS / state.divisions,
    lyric: syllables.map(syllable => syllable.textContent).join(""), phoneme: null,
    staff, voice: text(node, "voice") || "1", articulations: noteArticulations(node),
    tieStart: ties.some(tie => attribute(tie, "type") === "start"),
    tieStop: ties.some(tie => attribute(tie, "type") === "stop"),
    slurs: notations.flatMap(mark => elements(mark, "slur"))
      .map(slur => ({ type: attribute(slur, "type"), id: attribute(slur, "number") || "1" })),
  };
  if (attribute(node, "dynamics")) note.velocity = dynamic(number(attribute(node, "dynamics")));
  for (const mark of notations.flatMap(notation => elements(notation, "dynamics"))) {
    const value = dynamics(mark).value;
    if (value !== null) note.velocity = value;
  }
  note.velocityChanges = note.velocity === undefined ? [] : [{ tick: tickOn, value: note.velocity }];
  return note;
}

function measure(source, state, start, index, tempos, signatures) {
  const content = source?.content ?? source;
  let cursor = 0;
  let end = 0;
  let chordStart = null;
  for (const node of elements(content)) {
    if (node.localName === "attributes") {
      attributes(node, state, index, signatures);
    } else if (["backup", "forward"].includes(node.localName)) {
      const duration = number(text(node, "duration")) * TICKS / state.divisions;
      if (duration < 0) throw Error("MusicXML cursor duration must be nonnegative");
      cursor += node.localName === "backup" ? -duration : duration;
      if (cursor < -0.000001) throw Error("MusicXML backup precedes the measure");
      cursor = Math.max(0, cursor);
      end = Math.max(end, cursor);
      chordStart = null;
    } else if (node.localName === "direction") {
      direction(node, start + cursor, state.divisions, state.events, tempos);
    } else if (node.localName === "sound") {
      const offset = number(text(node, "offset")) * TICKS / state.divisions;
      if (attribute(node, "tempo")) tempos.push({ tickPosition: start + cursor + offset,
        bpm: number(attribute(node, "tempo")) });
      if (attribute(node, "dynamics")) state.events.push({ tick: start + cursor + offset,
        kind: "dynamic", value: dynamic(number(attribute(node, "dynamics"))) });
    } else if (node.localName === "note" && !child(node, "grace")) {
      const duration = number(text(node, "duration")) * TICKS / state.divisions;
      if (duration < 0) throw Error("MusicXML note duration must be nonnegative");
      const chord = !!child(node, "chord");
      if (chord && chordStart === null) throw Error("MusicXML chord has no preceding note");
      const onset = chord ? chordStart : cursor;
      chordStart = onset;
      const note = readNote(node, state, start + onset);
      if (note && duration > 0 && !child(node, "cue")) state.notes.push(note);
      if (!chord) cursor += duration;
      end = Math.max(end, onset + duration, cursor);
    }
  }
  const implicit = source?.implicit ?? attribute(source, "implicit") === "yes";
  return implicit ? end : Math.max(end, state.measureLength);
}

function connectNotes(notes) {
  notes.sort((a, b) => a.tickOn - b.tickOn);
  const ties = new Map();
  const slurs = new Map();
  const result = [];
  for (const note of notes) {
    const scope = `${note.staff}:${note.voice}`;
    const active = slurs.get(scope) || new Set();
    for (const slur of note.slurs.filter(slur => slur.type === "start")) active.add(slur.id);
    const stops = note.slurs.filter(slur => slur.type === "stop");
    for (const slur of stops) active.delete(slur.id);
    if (active.size) note.articulations.add("Slur");
    slurs.set(scope, active);
    const key = `${scope}:${note.key}:${note.detune}`;
    const previous = note.tieStop ? ties.get(key) : null;
    if (previous && Math.abs(previous.tickOff - note.tickOn) < 0.000001) {
      previous.tickOff = note.tickOff;
      previous.velocityChanges.push(...note.velocityChanges);
      previous.articulations.delete("Slur");
      for (const articulation of note.articulations) previous.articulations.add(articulation);
      if (!note.tieStart) ties.delete(key);
    } else {
      result.push(note);
      if (note.tieStart) ties.set(key, note);
      else ties.delete(key);
    }
  }
  return result;
}

function unique(events, key) {
  const values = new Map();
  for (const event of events) {
    const position = Math.round(event[key]);
    if (!values.has(position)) values.set(position, { ...event, [key]: position });
  }
  return Array.from(values.values()).sort((a, b) => a[key] - b[key]);
}

export function parseMusicXml(bytes, filename, DOMParser) {
  const root = document(bytes, DOMParser);
  const sources = parts(root);
  if (!sources.length) throw Error("MusicXML score has no parts");
  const states = sources.map(() => ({ divisions: 1, measureLength: 4 * TICKS,
    transpose: new Map(), notes: [], events: [] }));
  const tempos = [];
  const signatures = [];
  const count = Math.max(...sources.map(part => part.measures.length));
  let start = 0;
  for (let index = 0; index < count; index++) {
    const lengths = sources.map((part, partIndex) => part.measures[index]
      ? measure(part.measures[index], states[partIndex], start, index, tempos, signatures) : 0);
    start += Math.max(...lengths);
  }
  const tracks = [];
  for (let index = 0; index < sources.length; index++) {
    const state = states[index];
    const notes = connectNotes(state.notes);
    const staves = Array.from(new Set(notes.map(note => note.staff)));
    for (const staff of staves) {
      const staffNotes = notes.filter(note => note.staff === staff);
      const events = state.events.filter(event => !event.staff || event.staff === staff);
      const instrument = !notes.some(note => note.lyric);
      applyExpression(staffNotes, events);
      tracks.push({ name: sources[index].name + (staves.length > 1 ? ` (${staff})` : ""), instrument,
        notes: staffNotes.map(note => ({ key: note.key, detune: note.detune,
          tickOn: Math.round(note.tickOn), tickOff: Math.round(note.tickOff),
          lyric: instrument ? "" : note.lyric || "+", phoneme: null,
          dynamic: note.dynamic, dynamics: note.dynamics, articulations: note.articulations })),
        pitch: null });
    }
  }
  const tempoMap = unique(tempos, "tickPosition");
  const meterMap = unique(signatures, "measurePosition");
  if (!tempoMap.length || tempoMap[0].tickPosition > 0) tempoMap.unshift({ tickPosition: 0, bpm: 120 });
  if (!meterMap.length || meterMap[0].measurePosition > 0) {
    meterMap.unshift({ measurePosition: 0, numerator: 4, denominator: 4 });
  }
  return { formatVersion: 1, project: {
    name: text(child(root, "work"), "work-title") || text(root, "movement-title") || filename,
    tracks, tempos: tempoMap, timeSignatures: meterMap, measurePrefix: 0,
  } };
}
