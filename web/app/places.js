import { $, make, memory, t } from "./base.js";

const asked = (address, name, title) => title ? `${address}?${new URLSearchParams({ [name]: title })}` : "";
const FREE = [
  ["Project Gutenberg", title => asked("https://www.gutenberg.org/ebooks/search/", "query", title) || "https://www.gutenberg.org/"],
  ["Standard Ebooks", title => asked("https://standardebooks.org/ebooks", "query", title) || "https://standardebooks.org/ebooks"],
  ["Wikisource", title => { const site = `https://${memory.language.slice(0, 2)}.wikisource.org/`; return asked(`${site}w/index.php`, "search", title) || site; }],
  ["Internet Archive", title => asked("https://archive.org/search", "query", title) || "https://archive.org/details/texts"],
  ["StoryWeaver", title => asked("https://storyweaver.org.in/en/stories", "query", title) || "https://storyweaver.org.in/"],
];
const SHOPS = [
  ["Amazon", title => title ? `https://www.amazon.in/s?${new URLSearchParams({ k: title, i: "stripbooks" })}` : "https://www.amazon.in/books-used-books-textbooks/b?node=976389031"],
  ["Flipkart", title => `https://www.flipkart.com/search?${new URLSearchParams({ q: title || "books" })}`],
  ["Google Play", title => title ? `https://play.google.com/store/search?${new URLSearchParams({ q: title, c: "books" })}` : "https://play.google.com/store/books"],
  ["Pothi", title => asked("https://store.pothi.com/search/", "q", title) || "https://store.pothi.com/"],
];

function row(name, sites, title) {
  const line = make("p");
  line.append(make("span", t(name)), ...sites.map(([site, address]) => Object.assign(make("a", site, "act lined"), { href: address(title), target: "_blank", rel: "noreferrer" })));
  return line;
}
// Where a reader can get a book that is not here. With a title, each site opens on its own search for it.
export function drawPlaces(title = "") {
  $("places").replaceChildren(make("p", title ? t("look_for", { title }) : t("no_file")), row("free_sites", FREE, title), row("shops", SHOPS, title), make("small", t("sites_note")));
}
