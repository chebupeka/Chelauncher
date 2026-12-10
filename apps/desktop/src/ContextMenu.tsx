import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon, type IconName } from "./Icon";

export type MenuEntry = { label: string; icon?: IconName; hint?: string; danger?: boolean; disabled?: boolean; onSelect: () => void } | "separator";
type OpenMenu = (event: ReactMouseEvent | MouseEvent, entries: MenuEntry[], title?: string) => void;
type MenuState = { id: number; x: number; y: number; entries: MenuEntry[]; title?: string };

const MenuContext = createContext<OpenMenu>(() => undefined);
export const useContextMenu = () => useContext(MenuContext);

/** Replaces the WebView's page menu everywhere: things with actions open their own, fields get editing, the rest stays quiet. */
export function ContextMenuProvider({ children }: { children: ReactNode }) {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const opened = useRef(0);
  const show = useCallback((event: ReactMouseEvent | MouseEvent, entries: MenuEntry[] | null, title?: string) => {
    setMenu(entries?.some(entry => entry !== "separator") ? { id: ++opened.current, ...pointFor(event), entries, title } : null);
  }, []);
  const open = useCallback<OpenMenu>((event, entries, title) => { event.preventDefault(); show(event, entries, title); }, [show]);
  const close = useCallback(() => setMenu(null), []);

  useEffect(() => {
    function fallback(event: MouseEvent) {
      if (event.defaultPrevented) return;
      // Shift keeps the browser menu in dev builds, so the inspector stays one click away.
      if (import.meta.env.DEV && event.shiftKey) return;
      event.preventDefault();
      show(event, editEntries(event.target) ?? selectionEntries());
    }
    window.addEventListener("contextmenu", fallback);
    return () => window.removeEventListener("contextmenu", fallback);
  }, [show]);

  return <MenuContext.Provider value={open}>
    {children}
    {menu && <MenuPanel key={menu.id} menu={menu} onClose={close} />}
  </MenuContext.Provider>;
}

function MenuPanel({ menu, onClose }: { menu: MenuState; onClose: () => void }) {
  const panel = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(-1);
  const actionable = menu.entries.flatMap((entry, index) => entry !== "separator" && !entry.disabled ? [index] : []);

  // Measured before paint, so a menu near an edge opens towards the room it has.
  useLayoutEffect(() => {
    const element = panel.current;
    if (!element) return;
    const { width, height } = element.getBoundingClientRect();
    const left = menu.x + width + 8 > window.innerWidth ? Math.max(8, menu.x - width) : menu.x;
    const top = menu.y + height + 8 > window.innerHeight ? Math.max(8, menu.y - height) : menu.y;
    element.style.left = `${left}px`;
    element.style.top = `${top}px`;
    element.style.transformOrigin = `${left < menu.x ? "right" : "left"} ${top < menu.y ? "bottom" : "top"}`;
  }, [menu]);

  useEffect(() => {
    function pick(index: number) {
      const entry = menu.entries[index];
      onClose();
      if (entry && entry !== "separator" && !entry.disabled) entry.onSelect();
    }
    function outside(event: Event) { if (!panel.current?.contains(event.target as Node)) onClose(); }
    // Keys steer the menu without taking focus away from the field it edits.
    function keys(event: KeyboardEvent) {
      if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
        const position = actionable.indexOf(active);
        const last = actionable.length - 1;
        const next = event.key === "Home" ? 0 : event.key === "End" ? last : event.key === "ArrowDown" ? (position + 1) % actionable.length : position <= 0 ? last : position - 1;
        setActive(actionable[next] ?? -1);
      } else if ((event.key === "Enter" || event.key === " ") && active >= 0) {
        pick(active);
      } else {
        onClose();
        // Any other key carries on to the page; Escape only closes the menu, not the dialog under it.
        if (event.key !== "Escape") return;
      }
      event.preventDefault();
      event.stopPropagation();
    }
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("keydown", keys, true);
    window.addEventListener("wheel", onClose, { passive: true });
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("keydown", keys, true);
      window.removeEventListener("wheel", onClose);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
    };
  }, [menu, active, onClose]);

  return <div ref={panel} className="context-menu" role="menu" aria-label={menu.title ?? "Действия"} style={{ left: menu.x, top: menu.y }}>
    {menu.title && <div className="context-menu-title">{menu.title}</div>}
    {menu.entries.map((entry, index) => entry === "separator"
      ? <div key={index} className="context-menu-separator" role="separator" />
      : <button key={index} type="button" role="menuitem" tabIndex={-1} disabled={entry.disabled}
          className={`context-menu-item${entry.danger ? " danger" : ""}${active === index ? " active" : ""}`}
          onMouseDown={event => event.preventDefault()} onMouseEnter={() => setActive(entry.disabled ? -1 : index)} onMouseLeave={() => setActive(-1)}
          onClick={() => { onClose(); entry.onSelect(); }}>
          <span className="context-menu-icon">{entry.icon && <Icon name={entry.icon} size={15} />}</span>
          <span className="context-menu-label">{entry.label}</span>
          {entry.hint && <kbd>{entry.hint}</kbd>}
        </button>)}
  </div>;
}

/** The menu key and Shift+F10 report no pointer, so the menu opens at the focused element instead. */
function pointFor(event: ReactMouseEvent | MouseEvent) {
  if (event.clientX || event.clientY) return { x: event.clientX, y: event.clientY };
  const box = (event.target as Element).getBoundingClientRect?.();
  return box ? { x: box.left + 12, y: box.top + Math.min(box.height, 28) } : { x: 12, y: 12 };
}

type Field = HTMLInputElement | HTMLTextAreaElement;
// Only these input types expose a text selection.
const textInputs = new Set(["text", "search", "url", "tel", "password"]);

function editEntries(target: EventTarget | null): MenuEntry[] | null {
  const field = (target as Element | null)?.closest?.("input, textarea") as Field | null;
  if (!field || (field instanceof HTMLInputElement && !textInputs.has(field.type))) return null;
  const start = field.selectionStart ?? 0;
  const end = field.selectionEnd ?? 0;
  const selected = field.value.slice(start, end);
  const editable = !field.readOnly && !field.disabled;
  const secret = field instanceof HTMLInputElement && field.type === "password";
  // Edits go through execCommand so they land in the field's undo history and React sees the input event.
  const restore = () => { field.focus(); field.setSelectionRange(start, end); };
  return [
    { label: "Вырезать", icon: "scissors", hint: "Ctrl+X", disabled: !editable || !selected || secret, onSelect: () => { restore(); if (!document.execCommand("cut")) void navigator.clipboard.writeText(selected).then(() => { restore(); document.execCommand("delete"); }); } },
    { label: "Копировать", icon: "copy", hint: "Ctrl+C", disabled: !selected || secret, onSelect: () => { restore(); copyFallback(document.execCommand("copy"), selected); } },
    { label: "Вставить", icon: "clipboard", hint: "Ctrl+V", disabled: !editable, onSelect: () => { void readClipboard().then(text => { restore(); if (text) document.execCommand("insertText", false, text); }).catch(() => field.focus()); } },
    "separator",
    { label: "Выделить всё", icon: "select", hint: "Ctrl+A", disabled: !field.value, onSelect: () => { field.focus(); field.select(); } },
  ];
}

function selectionEntries(): MenuEntry[] | null {
  const text = window.getSelection()?.toString() ?? "";
  return text.trim() ? [{ label: "Копировать", icon: "copy", hint: "Ctrl+C", onSelect: () => copyFallback(document.execCommand("copy"), text) }] : null;
}

function copyFallback(copied: boolean, text: string) {
  if (!copied) void navigator.clipboard.writeText(text).catch(() => undefined);
}

/** Reading goes through the launcher itself: the WebView alone would ask for permission like a website. */
function readClipboard() {
  return "__TAURI_INTERNALS__" in window ? invoke<string>("plugin:clipboard-manager|read_text") : navigator.clipboard.readText();
}
