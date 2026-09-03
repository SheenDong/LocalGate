import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Ellipsis, Pencil, ShieldCheck, Trash2 } from "lucide-react";
import type { ProviderSummary } from "../../lib/contracts";

interface ProviderActionsMenuProps {
  provider: ProviderSummary;
  onEdit: () => void;
  onDelete: () => void;
  onSupplementalValidation: () => void;
}

export function ProviderActionsMenu({ provider, onEdit, onDelete, onSupplementalValidation }: ProviderActionsMenuProps) {
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState({ top: 0, right: 0 });
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const closeOnEscape = (event: KeyboardEvent) => { if (event.key === "Escape") setOpen(false); };
    const closeOutside = (event: PointerEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("keydown", closeOnEscape);
    document.addEventListener("pointerdown", closeOutside);
    return () => {
      document.removeEventListener("keydown", closeOnEscape);
      document.removeEventListener("pointerdown", closeOutside);
    };
  }, [open]);

  const host = document.getElementById("app-overlay-host");
  return (
    <>
      <button
        aria-expanded={open}
        aria-haspopup="menu"
        aria-label={`更多 ${provider.name}`}
        className="provider-object__more"
        onClick={(event) => {
          const bounds = event.currentTarget.getBoundingClientRect();
          setPosition({ top: bounds.bottom + 8, right: Math.max(12, window.innerWidth - bounds.right) });
          setOpen((current) => !current);
        }}
        title={`更多 ${provider.name}`}
        type="button"
      ><Ellipsis aria-hidden="true" size={19} /></button>
      {open && host && createPortal(
        <div className="provider-actions-menu" ref={menuRef} role="menu" style={position}>
          <button onClick={() => { setOpen(false); onEdit(); }} role="menuitem" type="button"><Pencil aria-hidden="true" size={16} />编辑 {provider.name}</button>
          {provider.missingCapabilities.length > 0 && <button onClick={() => { setOpen(false); onSupplementalValidation(); }} role="menuitem" type="button"><ShieldCheck aria-hidden="true" size={16} />补充验证 {provider.name}</button>}
          <button className="is-danger" onClick={() => { setOpen(false); onDelete(); }} role="menuitem" type="button"><Trash2 aria-hidden="true" size={16} />删除 {provider.name}</button>
        </div>,
        host,
      )}
    </>
  );
}
