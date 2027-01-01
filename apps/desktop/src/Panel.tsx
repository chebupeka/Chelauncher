import { useEffect, useRef, type ReactNode } from "react";
import { Icon } from "./Icon";
import { TransferAccess } from "./TransferAccess";
import { playerProblem } from "./playerProblem";
import "./panel.css";

/** Native modal keeps keyboard focus, including when a second panel opens over the first. */
export function Panel({
  title,
  kicker,
  close,
  children,
  footer,
  busy,
  wide,
  className = "",
}: {
  title: string;
  kicker?: string;
  close: () => void;
  children: ReactNode;
  footer?: ReactNode;
  busy?: boolean;
  wide?: boolean;
  className?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={ref}
      className={"tool-panel " + (wide ? "wide " : "") + className}
      aria-modal="true"
      aria-label={title}
      onCancel={(e) => {
        e.stopPropagation();
        e.preventDefault();
        if (!busy) close();
      }}
      onClick={(e) => {
        if (!busy && e.target === e.currentTarget) close();
      }}
    >
      <section>
        <header>
          <div>
            {kicker && <small>{kicker}</small>}
            <h2>{title}</h2>
          </div>
          {busy && <TransferAccess />}
          <button className="icon-button" disabled={busy} onClick={close} aria-label="Закрыть">
            <Icon name="close" size={18} />
          </button>
        </header>
        <div className="panel-body">{children}</div>
        {footer && <footer>{footer}</footer>}
      </section>
    </dialog>
  );
}
export function Tabs<T extends string>({
  items,
  value,
  change,
  disabled,
}: {
  items: [T, string][];
  value: T;
  change: (v: T) => void;
  disabled?: boolean;
}) {
  return (
    <div className="panel-tabs">
      {items.map(([id, text]) => (
        <button type="button" key={id} disabled={disabled} aria-pressed={id === value} onClick={() => change(id)}>
          {text}
        </button>
      ))}
    </div>
  );
}
export function ErrorNote({ message }: { message?: string }) {
  if (!message) return null;
  const { title, details } = playerProblem(message);
  return (
    <div className="problem-note" role="alert">
      {title}
      {details && (
        <details>
          <summary>Подробнее</summary>
          <div>{details}</div>
        </details>
      )}
    </div>
  );
}
