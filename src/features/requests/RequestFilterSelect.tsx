import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ChevronDown, Search } from "lucide-react";

export interface RequestFilterOption {
  value: string;
  label: string;
  keywords?: string[];
}

interface RequestFilterSelectProps {
  label: string;
  value: string;
  options: RequestFilterOption[];
  status?: "loading" | "ready" | "error";
  errorMessage?: string;
  onRetry?: () => void;
  onChange: (value: string) => void;
}

export function RequestFilterSelect({
  label,
  value,
  options,
  status = "ready",
  errorMessage = "选项加载失败",
  onRetry,
  onChange,
}: RequestFilterSelectProps) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const [position, setPosition] = useState({ left: 0, top: 0, width: 240 });
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const listboxId = `request-filter-${label}`;
  const selected = options.find((option) => option.value === value);
  const query = search.trim().toLocaleLowerCase();
  const filteredOptions = useMemo(() => {
    if (!query) return options;
    return options.filter((option) => [option.label, ...(option.keywords ?? [])]
      .some((keyword) => keyword.toLocaleLowerCase().includes(query)));
  }, [options, query]);

  const triggerValue = status === "loading"
    ? "正在加载选项"
    : status === "error"
      ? "加载失败"
      : selected?.label ?? options[0]?.label ?? `全部${label}`;

  const close = () => {
    setOpen(false);
    setSearch("");
  };

  const openMenu = () => {
    const bounds = triggerRef.current?.getBoundingClientRect();
    if (bounds) {
      const width = Math.max(240, bounds.width);
      setPosition({
        left: Math.max(12, Math.min(bounds.left, window.innerWidth - width - 12)),
        top: bounds.bottom + 6,
        width,
      });
    }
    const selectedIndex = options.findIndex((option) => option.value === value);
    setActiveIndex(Math.max(0, selectedIndex));
    setOpen(true);
  };

  useEffect(() => {
    if (!open) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        close();
        triggerRef.current?.focus();
      }
    };
    const closeOutside = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!triggerRef.current?.contains(target) && !panelRef.current?.contains(target)) close();
    };
    const closeOnViewportChange = () => close();
    document.addEventListener("keydown", closeOnEscape);
    document.addEventListener("pointerdown", closeOutside);
    window.addEventListener("resize", closeOnViewportChange);
    window.addEventListener("scroll", closeOnViewportChange, true);
    requestAnimationFrame(() => searchRef.current?.focus());
    return () => {
      document.removeEventListener("keydown", closeOnEscape);
      document.removeEventListener("pointerdown", closeOutside);
      window.removeEventListener("resize", closeOnViewportChange);
      window.removeEventListener("scroll", closeOnViewportChange, true);
    };
  }, [open]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  const select = (option: RequestFilterOption) => {
    close();
    onChange(option.value);
    triggerRef.current?.focus();
  };

  const handleKeyboard = (event: React.KeyboardEvent) => {
    if (status !== "ready" || filteredOptions.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActiveIndex((current) => (current + 1) % filteredOptions.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setActiveIndex((current) => (current - 1 + filteredOptions.length) % filteredOptions.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      select(filteredOptions[activeIndex] ?? filteredOptions[0]);
    }
  };

  const host = document.getElementById("app-overlay-host");
  return <div className="request-filter-select">
    <span className="request-filter-select__label">{label}</span>
    <button
      aria-expanded={open}
      aria-haspopup="listbox"
      aria-label={`${label}：${triggerValue}`}
      className="request-filter-select__trigger"
      onClick={() => open ? close() : openMenu()}
      ref={triggerRef}
      type="button"
    >
      <span>{triggerValue}</span>
      <ChevronDown aria-hidden="true" size={15} />
    </button>
    {open && host && createPortal(
      <div
        className="request-filter-menu"
        onKeyDown={handleKeyboard}
        ref={panelRef}
        style={position}
      >
        {status === "loading" && <p className="request-filter-menu__state">正在加载选项</p>}
        {status === "error" && <div className="request-filter-menu__state request-filter-menu__state--error">
          <p>{errorMessage}</p>
          <button onClick={onRetry} type="button">重新加载</button>
        </div>}
        {status === "ready" && options.length <= 1 && <p className="request-filter-menu__state">暂无可用选项</p>}
        {status === "ready" && options.length > 1 && <>
          <label className="request-filter-menu__search">
            <Search aria-hidden="true" size={15} />
            <input
              aria-activedescendant={filteredOptions[activeIndex] ? `${listboxId}-${activeIndex}` : undefined}
              aria-controls={listboxId}
              aria-label={`搜索${label}`}
              onChange={(event) => setSearch(event.target.value)}
              placeholder={`搜索${label}`}
              ref={searchRef}
              type="search"
              value={search}
            />
          </label>
          {filteredOptions.length === 0
            ? <p className="request-filter-menu__state">无匹配项</p>
            : <div aria-label={`${label}选项`} className="request-filter-menu__options" id={listboxId} role="listbox">
              {filteredOptions.map((option, index) => <button
                aria-selected={option.value === value}
                className={index === activeIndex ? "is-active" : ""}
                id={`${listboxId}-${index}`}
                key={option.value || "all"}
                onClick={() => select(option)}
                onPointerMove={() => setActiveIndex(index)}
                role="option"
                type="button"
              >{option.label}</button>)}
            </div>}
        </>}
      </div>,
      host,
    )}
  </div>;
}
