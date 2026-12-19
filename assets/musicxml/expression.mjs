import { attribute, child, elements, number, text } from "./xml.mjs";

const SYMBOL_VELOCITIES = {
  pppppp: 8, ppppp: 12, pppp: 16, ppp: 24, pp: 33, p: 49,
  mp: 64, mf: 80, f: 96, ff: 112, fff: 120, ffff: 124, fffff: 126, ffffff: 127,
};
const ATTACKS = new Set(["sf", "sfp", "sfpp", "sfz", "sffz", "sfffz", "fz", "rf", "rfz", "pf"]);
const ARTICULATIONS = {
  accent: "Accent", "strong-accent": "Accent", staccato: "Staccato",
  staccatissimo: "Staccato", "detached-legato": "Staccato", tenuto: "Tenuto",
  "breath-mark": "Breath", falloff: "Fall", scoop: "Scoop", doit: "Doit",
  harmonic: "Harmonics", "stopped": "Stopped", "snap-pizzicato": "Pizz.",
  "fingernails": "Pizz.", tremolo: "Tremolo", "glissando": "Portamento",
  "slide": "Portamento",
};
const TECHNIQUES = new Map([
  ["pizz", "Pizz."], ["pizzicato", "Pizz."], ["arco", "Arco"],
  ["con sord", "Con Sordino"], ["con sordino", "Con Sordino"],
  ["senza sord", "Senza Sordino"], ["senza sordino", "Senza Sordino"],
  ["col legno", "C. Legno"], ["sul pont", "Bridge"], ["sul ponticello", "Bridge"],
  ["sul tasto", "Fingerb."], ["ordinario", "Center"], ["ord", "Center"],
]);
const MIDI_FORTE = 90;
const MIDI_MAXIMUM = 127;
export const dynamic = value => Math.max(0, Math.min(1, value / 100 * MIDI_FORTE / MIDI_MAXIMUM));
export const matches = (event, note) => (!event.staff || event.staff === note.staff)
  && (!event.voice || event.voice === note.voice);

export function dynamics(node) {
  const marks = elements(node);
  const sustained = marks.find(mark => SYMBOL_VELOCITIES[mark.localName] !== undefined);
  const attack = marks.some(mark => ATTACKS.has(mark.localName));
  const fp = marks.some(mark => mark.localName === "fp");
  return { value: sustained ? SYMBOL_VELOCITIES[sustained.localName] / MIDI_MAXIMUM
    : fp ? SYMBOL_VELOCITIES.p / MIDI_MAXIMUM : null,
    attack: attack || fp };
}

export function direction(node, tick, divisions, events, tempos) {
  const offset = child(node, "offset");
  const visualTick = tick + number(offset?.textContent) * 480 / divisions;
  const sound = child(node, "sound");
  const soundOffset = child(sound, "offset");
  let playbackTick = tick;
  if (soundOffset) playbackTick += number(soundOffset.textContent) * 480 / divisions;
  else if (attribute(offset, "sound") === "yes") playbackTick = visualTick;
  const scope = { staff: text(node, "staff"), voice: text(node, "voice") };
  const add = event => events.push({ ...scope, ...event });
  let hasDynamics = false;
  for (const type of elements(node, "direction-type")) {
    for (const mark of elements(type)) {
      if (mark.localName === "dynamics") {
        const value = dynamics(mark);
        if (value.value !== null) {
          add({ tick: visualTick, kind: "dynamic", value: value.value });
          hasDynamics = true;
        }
        if (value.attack) add({ tick: visualTick, kind: "attack" });
      } else if (mark.localName === "wedge") {
        add({ tick: visualTick, kind: "wedge", type: attribute(mark, "type"),
          id: attribute(mark, "number") || "1", niente: attribute(mark, "niente") === "yes" });
      } else if (mark.localName === "words") {
        const words = mark.textContent.trim().toLowerCase().replace(/\.+$/, "");
        const articulation = TECHNIQUES.get(words);
        if (articulation) add({ tick: visualTick, kind: "technique", value: articulation });
      } else if (mark.localName === "metronome" && !attribute(sound, "tempo")) {
        const units = { maxima: 32, long: 16, breve: 8, whole: 4, half: 2,
          quarter: 1, eighth: 0.5, "16th": 0.25, "32nd": 0.125, "64th": 0.0625 };
        const unit = units[text(mark, "beat-unit")];
        const bpm = number(text(mark, "per-minute"), 0);
        if (unit && bpm > 0) tempos.push({ tickPosition: visualTick,
          bpm: bpm * unit * (2 - 2 ** -elements(mark, "beat-unit-dot").length) });
      }
    }
  }
  if (attribute(sound, "dynamics")) {
    // Playback values override the printed mark, including its playback offset.
    if (hasDynamics) {
      for (let index = events.length - 1; index >= 0; index--) {
        if (events[index].kind === "dynamic" && events[index].tick === visualTick
          && events[index].staff === scope.staff && events[index].voice === scope.voice) {
          events.splice(index, 1);
          break;
        }
      }
    }
    add({ tick: playbackTick, kind: "dynamic", value: dynamic(number(attribute(sound, "dynamics"))) });
  }
  if (attribute(sound, "tempo")) {
    const bpm = number(attribute(sound, "tempo"));
    if (bpm > 0) tempos.push({ tickPosition: playbackTick, bpm });
  }
}

export function noteArticulations(node) {
  const result = new Set();
  for (const notations of elements(node, "notations")) {
    const rows = elements(notations).flatMap(mark =>
      ["articulations", "technical", "ornaments"].includes(mark.localName) ? elements(mark) : [mark]);
    for (const mark of rows) {
      const value = ARTICULATIONS[mark.localName];
      if (value && attribute(mark, "type") !== "stop") result.add(value);
      if (mark.localName === "dynamics" && dynamics(mark).attack) result.add("Accent");
    }
  }
  return result;
}

function timeline(events) {
  const points = new Map();
  const open = new Map();
  let current = 0.5;
  for (const event of events) {
    if (event.kind === "dynamic") {
      current = event.value;
      points.set(event.tick, { tick: event.tick, value: current, ramp: open.size > 0 });
      for (const wedge of open.values()) {
        if (wedge.tick === event.tick) wedge.value = current;
      }
    } else if (event.kind === "wedge") {
      const id = `${event.staff}:${event.voice}:${event.id}`;
      if (["crescendo", "diminuendo"].includes(event.type)) {
        const start = event.niente && event.type === "crescendo" ? 0 : current;
        points.set(event.tick, { tick: event.tick, value: start, ramp: false });
        open.set(id, { ...event, value: start });
      } else if (event.type === "stop" && open.has(id)) {
        const start = open.get(id);
        open.delete(id);
        const explicit = events.find(mark => mark.kind === "dynamic" && mark.tick === event.tick);
        const target = event.niente && start.type === "diminuendo" ? 0
          : explicit?.value ?? Math.max(0, Math.min(1, start.value + (start.type === "crescendo" ? 0.2 : -0.2)));
        const startPoint = points.get(start.tick);
        if (startPoint) startPoint.ramp = true;
        points.set(event.tick, { tick: event.tick, value: target, ramp: false });
        current = target;
      }
    }
  }
  return Array.from(points.values()).sort((a, b) => a.tick - b.tick);
}

function sample(points, tick) {
  let previous = { tick: 0, value: 0.5, ramp: false };
  for (const point of points) {
    if (point.tick > tick) {
      if (!previous.ramp) return previous.value;
      return previous.value + (point.value - previous.value) * (tick - previous.tick) / (point.tick - previous.tick);
    }
    previous = point;
  }
  return previous.value;
}

function controlPoints(points, begin, end) {
  const result = [[begin, sample(points, begin)]];
  for (let index = 0; index < points.length; index++) {
    const point = points[index];
    if (point.tick <= begin || point.tick > end) continue;
    if (!points[index - 1]?.ramp && point.tick > begin + 1) {
      result.push([point.tick - 1, sample(points, point.tick - 1)]);
    }
    result.push([point.tick, point.value]);
  }
  result.push([end, sample(points, end)]);
  return Array.from(new Map(result.map(([tick, value]) => [Math.round(tick), value])));
}

export function applyExpression(notes, events) {
  events.sort((a, b) => a.tick - b.tick);
  const timelines = new Map();
  for (const note of notes) {
    const scope = `${note.staff}:${note.voice}`;
    if (!timelines.has(scope)) {
      const scoped = events.filter(event => matches(event, note));
      timelines.set(scope, { events: scoped, points: timeline(scoped) });
    }
    const scoped = timelines.get(scope);
    const velocityChanges = note.velocityChanges;
    const levelAt = tick => {
      const change = velocityChanges.findLast(change => change.tick <= tick);
      const adjustment = change ? change.value - sample(scoped.points, change.tick) : 0;
      return Math.max(0, Math.min(1, sample(scoped.points, tick) + adjustment));
    };
    const baseline = levelAt(note.tickOn);
    if (velocityChanges.length || scoped.points.length) note.dynamic = baseline;
    const positions = new Set(controlPoints(scoped.points, note.tickOn, note.tickOff).map(([tick]) => tick));
    for (const change of velocityChanges) {
      positions.add(Math.round(change.tick));
      if (change.tick > note.tickOn + 1) positions.add(Math.round(change.tick) - 1);
    }
    note.dynamics = Array.from(positions).sort((a, b) => a - b)
      .map(tick => [tick - Math.round(note.tickOn), levelAt(tick) - baseline]);
    const techniques = new Map();
    for (const event of scoped.events) {
      if (event.tick > note.tickOn) break;
      if (event.kind === "technique") {
        const family = ["Pizz.", "Arco", "C. Legno"].includes(event.value) ? "bow"
          : ["Con Sordino", "Senza Sordino"].includes(event.value) ? "mute" : "position";
        techniques.set(family, event.value);
      }
      if (event.kind === "attack" && Math.round(event.tick) === Math.round(note.tickOn)) note.articulations.add("Accent");
    }
    for (const value of techniques.values()) note.articulations.add(value);
    note.articulations = Array.from(note.articulations);
  }
}
