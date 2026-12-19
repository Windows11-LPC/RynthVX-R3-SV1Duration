export const elements = (node, name) => Array.from(node?.childNodes || [])
  .filter(child => child.nodeType === 1 && (!name || child.localName === name));
export const child = (node, name) => elements(node, name)[0];
export const text = (node, name) => child(node, name)?.textContent.trim() || "";
export const attribute = (node, name) => node?.getAttribute(name) || "";

export function number(value, fallback = 0) {
  if (value === "" || value == null) return fallback;
  const result = Number(value);
  if (!Number.isFinite(result)) throw Error(`Invalid MusicXML number: ${value}`);
  return result;
}

export function document(bytes, DOMParser) {
  const encoding = bytes[0] === 255 && bytes[1] === 254 ? "utf-16le"
    : bytes[0] === 254 && bytes[1] === 255 ? "utf-16be" : "utf-8";
  const source = new TextDecoder(encoding, { fatal: true }).decode(bytes);
  const errors = [];
  const parser = new DOMParser({ onError: (level, message) => errors.push(message) });
  const result = parser.parseFromString(source, "application/xml");
  if (errors.length || !result.documentElement) {
    throw Error(`Invalid MusicXML: ${errors[0] || "missing document element"}`);
  }
  return result.documentElement;
}
