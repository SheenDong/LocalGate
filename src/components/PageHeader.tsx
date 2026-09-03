import type { ReactNode } from "react";

export interface PageHeaderProps {
  title: string;
  actions?: ReactNode;
  summary?: ReactNode;
  className?: string;
}

export function PageHeader({ title, actions, summary, className = "" }: PageHeaderProps) {
  return (
    <header className={`page-header ${className}`.trim()}>
      <div className="page-header__identity">
        <h1>{title}</h1>
        {summary && <div className="page-header__summary">{summary}</div>}
      </div>
      {actions && <div className="page-header__actions">{actions}</div>}
    </header>
  );
}
