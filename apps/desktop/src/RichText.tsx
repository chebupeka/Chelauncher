import { Fragment, createElement, type ReactNode, useMemo } from "react";
import { launcherApi } from "./api";

/* Project pages come from CurseForge and Modrinth as HTML. It is parsed into an inert document and
   rebuilt from an allowlist, so scripts, styles, frames and event attributes never reach the window. */

const kept = new Set(["p", "div", "section", "article", "header", "footer", "blockquote", "pre", "code", "ul", "ol", "li", "h1", "h2", "h3", "h4", "h5", "h6",
  "table", "thead", "tbody", "tr", "td", "th", "hr", "br", "figure", "figcaption", "details", "summary",
  "span", "strong", "b", "em", "i", "u", "s", "del", "sup", "sub", "small", "mark", "kbd"]);
const removed = new Set(["script", "style", "noscript", "object", "embed", "form", "input", "button", "select", "textarea", "template", "svg", "math", "link", "meta", "title", "head"]);
const empty = new Set(["hr", "br"]);
// These hold only other elements; stray whitespace between their rows is not valid inside them.
const structural = new Set(["ul", "ol", "table", "thead", "tbody", "tr"]);

/** A safe web address for a link or picture; CurseForge wraps outside links in a twice-encoded redirect. */
export function webAddress(value: string | null, base: string): string | null {
  if (!value) return null;
  try {
    let url = new URL(value, base);
    const remote = url.pathname === "/linkout" ? url.searchParams.get("remoteUrl") : null;
    if (remote) url = new URL(decodeURIComponent(remote));
    return url.protocol === "https:" || url.protocol === "http:" ? url.href : null;
  } catch { return null; }
}

function youtubeId(src: string) {
  return /(?:youtube(?:-nocookie)?\.com\/embed\/|youtu\.be\/)([\w-]{6,})/.exec(src)?.[1] ?? null;
}

function openOutside(href: string) {
  void launcherApi.openLink(href);
}

function build(node: ChildNode, base: string, key: string): ReactNode {
  if (node.nodeType === Node.TEXT_NODE) return node.textContent;
  if (node.nodeType !== Node.ELEMENT_NODE) return null;
  const element = node as Element;
  const tag = element.tagName.toLowerCase();
  if (removed.has(tag)) return null;
  const children = () => Array.from(element.childNodes, (child, index) =>
    structural.has(tag) && child.nodeType === Node.TEXT_NODE && !child.textContent?.trim() ? null : build(child, base, `${key}.${index}`));
  if (tag === "iframe") {
    const video = youtubeId(element.getAttribute("src") ?? "");
    return video ? <button type="button" key={key} className="rt-video" onClick={() => openOutside(`https://www.youtube.com/watch?v=${video}`)}>▶ YouTube</button> : null;
  }
  if (tag === "img") {
    const src = webAddress(element.getAttribute("src"), base);
    const width = Number(element.getAttribute("width"));
    return src ? <img key={key} src={src} alt={element.getAttribute("alt") ?? ""} loading="lazy" width={width > 0 ? width : undefined} /> : null;
  }
  if (tag === "a") {
    const href = webAddress(element.getAttribute("href"), base);
    return href
      ? <a key={key} href={href} title={href} onClick={event => { event.preventDefault(); openOutside(href); }}>{children()}</a>
      : <span key={key}>{children()}</span>;
  }
  const centered = tag === "center" || /text-align:\s*center/i.test(element.getAttribute("style") ?? "");
  if (!kept.has(tag)) return tag === "center" ? <div key={key} className="rt-center">{children()}</div> : <Fragment key={key}>{children()}</Fragment>;
  return createElement(tag, { key, className: centered ? "rt-center" : undefined }, empty.has(tag) ? undefined : children());
}

export function RichText({ html, base }: { html: string; base: string }) {
  const content = useMemo(() => {
    const document = new DOMParser().parseFromString(html, "text/html");
    return Array.from(document.body.childNodes, (node, index) => build(node, base, String(index)));
  }, [html, base]);
  return <div className="rich-text">{content}</div>;
}
