import DOMPurify from "dompurify";
import { marked } from "marked";

marked.setOptions({ gfm: true, breaks: false });

/** Notes and old sessions are untrusted text: no scripts, forms, remote images or styles get through. */
export const markdown = (text: string) =>
  DOMPurify.sanitize(marked.parse(text, { async: false }), { FORBID_TAGS: ["style", "form", "input", "button", "iframe", "img", "video", "audio", "svg", "math"], FORBID_ATTR: ["style", "id", "class"] });

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** Search marks matches with two control characters. Everything else is escaped. */
export const snippet = (s: string) => esc(s.replace(/\s+/g, " ")).replaceAll("\u0002", "<mark>").replaceAll("\u0003", "</mark>");

export type Said = { who: "user" | "assistant"; text: string };

/** Splits a part of a stored session into messages and adds them to the ones before it. */
export function messages(text: string, before: Said[] = []): Said[] {
  const parts = text.split(/^## (user|assistant)\s*$/m);
  const said = [...before];
  // One message can be longer than a part. The rest of it then comes first.
  const last = said.at(-1);
  if (last && parts[0]?.trim()) said[said.length - 1] = { ...last, text: last.text + "\n" + parts[0].trimEnd() };
  for (let i = 1; i < parts.length; i += 2) {
    const body = (parts[i + 1] ?? "").trim();
    if (body) said.push({ who: parts[i] as Said["who"], text: body });
  }
  return said;
}
