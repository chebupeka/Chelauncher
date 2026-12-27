import { useState, useEffect } from "react";
import { readError } from "./api";
import { playerProblem } from "./playerProblem";
import { Icon } from "./Icon";
import successIcon from "./assets/icons/success.png";
import errorIcon from "./assets/icons/error.png";
import infoIcon from "./assets/icons/info.png";

type Notice = { text: string; kind: "success" | "error" | "info"; details?: string; expanded?: boolean };
const noticeIcons: Record<Notice["kind"], string> = { success: successIcon, error: errorIcon, info: infoIcon };
export function useNotifications() {
  const [notice, setNotice] = useState<Notice | null>(null);
  useEffect(() => {
    if (!notice || notice.kind === "error" || notice.expanded) return;
    const timeout = window.setTimeout(() => setNotice(null), notice.details || notice.text.length > 100 ? 10000 : 3500);
    return () => window.clearTimeout(timeout);
  }, [notice]);
  function notify(text: string, kind: Notice["kind"] = "success", details?: string) {
    if (kind === "error") {
      const problem = playerProblem(text);
      text = problem.title;
      details = [problem.details, details].filter(Boolean).join("\n") || undefined;
    }
    setNotice((current) => {
      if (current?.kind !== "error") return { text, kind, details };
      if (kind !== "error" || current.text === text || current.details?.split("\n").includes(text)) return current;
      return { ...current, details: [current.details, text, details].filter(Boolean).join("\n") };
    });
  }
  function fail(error: unknown) {
    notify(readError(error), "error");
  }
  return { notice, notify, fail, setNotice };
}
export type Notifications = ReturnType<typeof useNotifications>;
export function NoticeToast({ notice, setNotice }: Notifications) {
  if (!notice) return null;
  return (
    <div
      className="toast"
      key={notice.text}
      data-kind={notice.kind}
      role={notice.kind === "error" ? "alert" : "status"}
    >
      <span className="toast-icon" aria-hidden="true">
        <img src={noticeIcons[notice.kind]} alt="" />
      </span>
      <div className="toast-text">
        <span>{notice.text}</span>
        {notice.details && (
          <details
            open={!!notice.expanded}
            onToggle={(e) => {
              const expanded = e.currentTarget.open;
              setNotice((prev) => (prev === notice && !!prev.expanded !== expanded ? { ...prev, expanded } : prev));
            }}
          >
            <summary>Подробнее</summary>
            <span>{notice.details}</span>
          </details>
        )}
      </div>
      <button aria-label="Закрыть сообщение" onClick={() => setNotice(null)}>
        <Icon name="close" size={14} />
      </button>
    </div>
  );
}
