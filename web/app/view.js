import { $, grow, reading } from "./base.js";
import { Light } from "./light.js";
import { closeMeaning } from "./book.js";
import { closeNote } from "./scroll.js";
import { left } from "./text.js";
import { halt } from "./voice.js";

const leaves = [], changes = [];
export const onLeave = act => leaves.push(act);
export const onChange = act => changes.push(act);
export const changed = () => changes.forEach(act => act());

export function view(name) {
  if (name !== "read") { halt(); closeNote(); closeMeaning(); left(); if (reading()) leaves.forEach(act => act()); changed(); }
  $("options").hidden = true;
  $("aa").setAttribute("aria-expanded", false);
  grow(() => { document.body.dataset.view = name; });
  Light.room(name === "read" ? .6 : 1);
}
export function clear() {
  $("said").className = "";
  $("main").className = "";
  for (const id of ["front", "said", "main", "cards"]) $(id).replaceChildren();
}
