import { useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";
import { LoaderCircle, Trash2 } from "lucide-react";

interface ProviderDeleteDialogProps {
  deleting: boolean;
  error: string;
  onCancel: () => void;
  onConfirm: () => void;
  providerName: string;
}

export function ProviderDeleteDialog({ deleting, error, onCancel, onConfirm, providerName }: ProviderDeleteDialogProps) {
  const titleId = useId();
  const descriptionId = useId();
  const dialogRef = useRef<HTMLElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const host = document.getElementById("app-overlay-host");

  useEffect(() => {
    cancelRef.current?.focus();
  }, []);

  function handleKeyDown(event: React.KeyboardEvent<HTMLElement>) {
    if (event.key === "Escape" && !deleting) {
      event.preventDefault();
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
      <button
        aria-label="取消删除"
        className="provider-delete-overlay__scrim"
        disabled={deleting}
        onClick={onCancel}
        tabIndex={-1}
        type="button"
      />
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
          <span aria-hidden="true" className="provider-delete-dialog__icon"><Trash2 size={22} /></span>
          <div>
            <h2 id={titleId}>删除供应商</h2>
            <p id={descriptionId}>确定删除“{providerName}”吗？供应商配置、本地凭据，以及失去最后有效来源的客户端模型引用将一并移除。此操作无法撤销。</p>
          </div>
        </div>
        {error && <p className="provider-delete-dialog__error" role="alert">删除失败：{error}。供应商仍保留，请重试。</p>}
        <div className="provider-delete-dialog__actions">
          <button className="button-secondary" disabled={deleting} onClick={onCancel} ref={cancelRef} type="button">取消</button>
          <button className="button-destructive" disabled={deleting} onClick={onConfirm} type="button">
            {deleting ? <LoaderCircle aria-hidden="true" className="is-spinning" size={16} /> : <Trash2 aria-hidden="true" size={16} />}
            {deleting ? "正在删除" : "确认删除"}
          </button>
        </div>
      </section>
    </div>,
    host,
  );
}
