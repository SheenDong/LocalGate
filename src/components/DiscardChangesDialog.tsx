import { useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";
import { CircleAlert, X } from "lucide-react";

interface DiscardChangesDialogProps {
  onCancel: () => void;
  onConfirm: () => void;
}

export function DiscardChangesDialog({ onCancel, onConfirm }: DiscardChangesDialogProps) {
  const titleId = useId();
  const descriptionId = useId();
  const dialogRef = useRef<HTMLElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const host = document.getElementById("app-overlay-host");

  useEffect(() => {
    cancelRef.current?.focus();
  }, []);

  function handleKeyDown(event: React.KeyboardEvent<HTMLElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
      return;
    }
    if (event.key !== "Tab") return;
    const focusable = dialogRef.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)");
    if (!focusable?.length) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  if (!host) return null;
  return createPortal(
    <div className="provider-delete-overlay">
      <button aria-label="继续编辑" className="provider-delete-overlay__scrim" onClick={onCancel} tabIndex={-1} type="button" />
      <section
        aria-describedby={descriptionId}
        aria-labelledby={titleId}
        aria-modal="true"
        className="provider-delete-dialog"
        onKeyDown={handleKeyDown}
        ref={dialogRef}
        role="dialog"
      >
        <div className="provider-delete-dialog__body">
          <span aria-hidden="true" className="provider-delete-dialog__icon"><CircleAlert size={22} /></span>
          <div>
            <h2 id={titleId}>放弃未保存的模型选择？</h2>
            <p id={descriptionId}>当前模型选择尚未保存。放弃更改后，抽屉将关闭并恢复为已保存配置。</p>
          </div>
        </div>
        <div className="provider-delete-dialog__actions">
          <button className="button-secondary" onClick={onCancel} ref={cancelRef} type="button">继续编辑</button>
          <button className="button-destructive" onClick={onConfirm} type="button"><X aria-hidden="true" size={16} />放弃更改</button>
        </div>
      </section>
    </div>,
    host,
  );
}
