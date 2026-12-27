"use strict";
const $ = selector => document.querySelector(selector);
const tabs = ["Fighters","Arenas","Music","Movies","VFX","Voices","SFX","Images","Resources"];
const {fighters, arenas, source, ...lists} = window.BRONX;
const items = tabs.slice(2).flatMap(type => lists[type.toLowerCase()].map(x => ({type, ...x})));
// The gallery's own copies of the movies, which browsers can play.
for (const x of items) if (x.type === "Movies") x.file = x.file.replace(".AVI", ".mp4");
const notes = {
  Music: "The disc's CD audio tracks, lossless.",
  Movies: "TrueMotion movies converted to H.264.",
  VFX: "Hit effects at their original size. The game's effect colors are not known, so the shades of gray show the color numbers.",
  Voices: "Win, lose and story speech.",
  SFX: "Samples from the sound chip's tone banks, at 11,025 Hz without instrument envelopes.",
  Images: "Character paintings, gang emblems, sheets of menu graphics, and the texture sheets of every fighter and arena.",
  Resources: "Original disc files. Formats that are not decoded yet are only here."
};
const banks = {BAS:"Moves", END:"Ending", ...Object.fromEntries(fighters.map(f => [f.code, "With " + f.name]))};
const sheets = [
  ...fighters.flatMap(f => f.models.map(m => ({type:"Images", name:f.name + " · " + m.name, kind:"Textures", file:m.texture}))),
  ...arenas.flatMap(a => a.images.map(([n, file]) => ({type:"Images", name:a.name + " · " + n.replace("_"," "), kind:"Arena", file})))
];
const entries = type => items.filter(x => x.type === type).concat(type === "Images" ? sheets : []);
const time = s => Math.floor(s/60) + ":" + String(s%60).padStart(2,"0");
const bytes = n => n < 1024 ? n + " B" : n < 1048576 ? (n/1024).toFixed(1) + " KB" : (n/1048576).toFixed(1) + " MB";
function el(tag, text, cls) {
  const n = document.createElement(tag);
  if (text !== undefined) n.textContent = text;
  if (cls) n.className = cls;
  return n;
}
function button(name, click, pressed) {
  const b = el("button", name);
  b.type = "button";
  b.onclick = click;
  if (pressed !== undefined) b.setAttribute("aria-pressed", pressed);
  return b;
}
const press = (parent, on) => { for (const b of parent.querySelectorAll("button")) b.setAttribute("aria-pressed", b === on); };
function link(name, href) {
  const a = el("a", name);
  a.href = href;
  a.download = "";
  return a;
}

let tab, viewer, who = 0, costume = 0, place = 0, clip = "BAS_000";
// 3D
async function show(name, arena) {
  $("#status").textContent = "Loading…";
  try {
    viewer ??= new Viewer($("#canvas"));
    viewer.onframe ??= frame;
    if (!await viewer.load(name, arena)) return false;
    $("#status").textContent = "";
    return true;
  } catch (e) { $("#status").textContent = e.message; return false; }
}
function frame() {
  if (!viewer.clip) return;
  const n = Math.floor(viewer.time);
  $("#seek").max = viewer.frames - 1;
  $("#seek").value = n;
  $("#frame").textContent = String(n+1).padStart(3,"0") + " / " + String(viewer.frames).padStart(3,"0");
  $("#play").textContent = viewer.playing ? "❚❚" : "▶";
}
function select(name) {
  clip = name;
  viewer.play(name);
  viewer.playing = true;
  for (const b of $("#clips").querySelectorAll("button")) b.setAttribute("aria-pressed", b.dataset.clip === name);
}
function clips() {
  const list = $("#clips"), words = $("#find").value.toLowerCase().split(/\s+/);
  list.replaceChildren();
  let group, bank;
  for (const [name, frames] of fighters[who].models[costume].clips) {
    const [code, number] = name.split("_"), title = banks[code];
    if (!words.every(w => (title + " " + name).toLowerCase().includes(w))) continue;
    if (code !== bank) {
      bank = code;
      group = el("details");
      group.open = code === "BAS" || code === clip.split("_")[0] || !!$("#find").value;
      group.append(el("summary", title));
      list.append(group);
    }
    const b = button(number, () => select(name), name === clip);
    b.dataset.clip = name;
    b.title = name + ", " + frames + " frames";
    b.append(el("span", frames));
    group.append(b);
  }
  if (!list.children.length) list.append(el("p", "No animation matches."));
}
async function fighter() {
  const f = fighters[who], m = f.models[costume];
  $("#who").textContent = f.name;
  $("#facts").textContent = f.weapon + " · " + m.polygons + " polygons · " + m.textures + " textures · " + m.clips.length + " animations";
  $("#costumes").replaceChildren(...f.models.map((m, i) => button(m.name, () => { costume = i; fighter(); }, i === costume)));
  $("#links").replaceChildren(link("Download GLB", m.file), link("Texture sheet", m.texture));
  if (!m.clips.some(c => c[0] === clip)) clip = "BAS_000";
  clips();
  if (await show(m.file, false)) select(clip);
}
async function arena() {
  const a = arenas[place];
  $("#who").textContent = a.name;
  $("#facts").textContent = a.images.length + " textures";
  $("#links").replaceChildren(link("Download GLB", a.file), ...a.images.map(([n, file]) => link(n.replace("_"," "), file)));
  await show(a.file, true);
}
function scene(isArena) {
  const list = isArena ? arenas : fighters, draw = isArena ? arena : fighter;
  $("#picks").replaceChildren(...list.map((x, i) => {
    const b = button(x.name, () => { if (isArena) place = i; else who = i; press($("#picks"), b); draw(); }, i === (isArena ? place : who));
    return b;
  }));
  $("#scene").classList.toggle("arena", isArena);
  $("#costumes").replaceChildren();
  draw();
}
$("#play").onclick = () => {
  if (viewer.ended) { viewer.time = 0; viewer.ended = false; viewer.playing = true; } else viewer.playing = !viewer.playing;
};
$("#seek").oninput = e => { viewer.playing = false; viewer.ended = false; viewer.time = +e.target.value; };
$("#speed").onchange = e => { viewer.speed = +e.target.value; };
$("#loop").onchange = e => { viewer.loop = e.target.checked; viewer.ended = false; };
$("#follow").onchange = e => { viewer.follow = e.target.checked; };
$("#smooth").onchange = e => viewer.filter(e.target.checked);
$("#find").oninput = clips;
$("#canvas").onkeydown = e => {
  if (tab !== "Fighters") return;
  const all = fighters[who].models[costume].clips.map(c => c[0]), i = all.indexOf(clip);
  if (e.key === " ") $("#play").click();
  else if (e.key === "ArrowRight" && i+1 < all.length) select(all[i+1]);
  else if (e.key === "ArrowLeft" && i) select(all[i-1]);
  else return;
  e.preventDefault();
};

// Files
let shown = [], index = 0, timer;
function animate(image, frames) {
  let i = 0;
  return setInterval(() => { i = (i+1) % frames.length; image.src = frames[i]; }, 1000/15);
}
function picture(x, lazy) {
  const im = el("img");
  im.alt = "";
  if (lazy) im.loading = "lazy";
  im.src = x.file;
  return im;
}
function card(x, i) {
  if (["Music","Voices","SFX"].includes(x.type)) {
    const row = el("div", undefined, "row"), player = el("audio");
    player.controls = true;
    player.preload = "none";
    player.src = x.file;
    player.setAttribute("aria-label", x.name);
    // One sound at a time.
    player.onplay = () => { for (const p of document.querySelectorAll("audio")) if (p !== player) p.pause(); };
    player.onended = () => { if (x.type === "Music") row.nextElementSibling?.querySelector("audio").play(); };
    row.append(el("b", x.name), el("small", x.seconds ? time(x.seconds) : ""), player, link("Save", x.file));
    return row;
  }
  if (x.type === "Resources") {
    const row = el("div", undefined, "row");
    row.append(el("b", x.name), el("small", bytes(x.bytes)), link("Save", x.file));
    return row;
  }
  const b = button("", () => open(i)), art = el("div", undefined, "art");
  b.className = "card";
  if (x.type === "Movies") {
    const v = el("video");
    v.preload = "metadata";
    v.muted = true;
    v.src = x.file + "#t=4";
    art.append(v);
  } else {
    const im = picture(x, true);
    art.append(im);
    if (x.frames) b.onmouseenter = () => { const t = animate(im, x.frames); b.onmouseleave = () => { clearInterval(t); im.src = x.file; }; };
  }
  b.append(art, el("b", x.name), el("small", x.frames ? x.frames.length + " frames" : x.kind || x.type));
  return b;
}
function browse() {
  const words = $("#search").value.toLowerCase().split(/\s+/);
  shown = entries(tab).filter(x => words.every(w => (x.name + " " + (x.kind || "")).toLowerCase().includes(w)));
  $("#grid").className = ["Music","Voices","SFX","Resources"].includes(tab) ? "rows" : "";
  $("#grid").replaceChildren(...shown.map(card));
  if (!shown.length) $("#grid").append(el("p", "Nothing matches."));
}
const dialog = $("dialog");
function open(i) {
  if (!shown[i]) return;
  index = i;
  clearInterval(timer);
  const x = shown[i];
  $("#name").textContent = x.name;
  let view;
  if (x.type === "Movies") {
    view = el("video");
    view.controls = view.autoplay = true;
    view.src = x.file;
  } else {
    view = picture(x);
    if (x.frames) timer = animate(view, x.frames);
  }
  $("#display").replaceChildren(view);
  $("#more").replaceChildren(el("span", (i+1) + " / " + shown.length), link("Save", x.file));
  $("#back").disabled = !i;
  $("#ahead").disabled = i === shown.length - 1;
  if (!dialog.open) dialog.showModal();
}
$("#back").onclick = () => open(index-1);
$("#ahead").onclick = () => open(index+1);
$("#close").onclick = () => dialog.close();
dialog.onclose = () => { clearInterval(timer); $("#display").replaceChildren(); };
dialog.onkeydown = e => {
  if (e.target.matches("video")) return;
  if (e.key === "ArrowLeft") open(index-1);
  if (e.key === "ArrowRight") open(index+1);
};
$("#search").oninput = browse;

function go(name) {
  tab = name;
  const three = name === "Fighters" || name === "Arenas";
  $("#scene").hidden = !three;
  $("#files").hidden = three;
  $("#grid").replaceChildren();
  if (three) return scene(name === "Arenas");
  $("#title").textContent = name;
  $("#note").textContent = notes[name];
  $("#search").value = "";
  browse();
}
$("#disc").textContent = source;
for (const name of tabs) {
  const n = name === "Fighters" ? fighters.length : name === "Arenas" ? arenas.length : entries(name).length;
  const b = button(name, () => { press($("nav"), b); location.hash = name; go(name); }, false);
  b.append(el("span", n));
  $("nav").append(b);
}
const first = Math.max(0, tabs.indexOf(location.hash.slice(1)));
$("nav").children[first].click();
