import { memory } from "./base.js";

const RECENT = 8, MOST = 4, SHORT = 3, STEM = 5;
const stems = text => new Set((text.toLowerCase().match(/[\p{L}\p{M}\p{N}]+/gu) ?? []).filter(word => word.length > SHORT).map(word => word.slice(0, STEM)));

// The books read last, and then older ones, or ones that were only found, whose title, writer or search has the words said now.
// It is all here in the browser and small, so looking through it takes no request and under a millisecond.
export function remembered(said, label) {
  const recent = memory.shelf.slice(0, RECENT), seen = new Set(recent.map(item => item.title)), wanted = stems(said), rest = [];
  const add = (item, words, asked) => { if (item.title && !seen.has(item.title)) { seen.add(item.title); rest.push({ item, asked, has: stems(`${item.title} ${item.by} ${item.why ?? ""} ${words}`) }); } };
  for (const search of memory.searches) for (const item of search.found) if (item.kind === "book") add(item, search.words, search.words);
  for (const item of memory.shelf.slice(RECENT)) add(item, "", "");
  const count = word => rest.reduce((n, { has }) => n + has.has(word), 0), weights = new Map([...wanted].map(word => [word, Math.log(1 + rest.length / Math.max(1, count(word)))]));
  const found = rest.map(one => ({ ...one, score: [...wanted].reduce((sum, word) => sum + (one.has.has(word) ? weights.get(word) : 0), 0) })).filter(one => one.score > 0).sort((one, other) => other.score - one.score);
  return [...recent.map(label), ...found.slice(0, MOST).map(({ item, asked }) => `${item.title}: ${item.by}${asked ? `, never opened, found earlier for: ${asked}` : ", read long ago"}`)];
}
