import type { ComponentType } from "react";
import type { LucideProps } from "lucide-react";
import {
  Activity,
  Building2,
  Cable,
  ListTree,
  Settings,
  WalletCards,
} from "lucide-react";

export type NavigationId =
  | "overview"
  | "providers"
  | "clients"
  | "requests"
  | "usage"
  | "settings";

export type PageLayoutMode = "scene" | "fluid" | "form";

export interface NavigationItem {
  id: NavigationId;
  label: string;
  icon: ComponentType<LucideProps>;
  layout: PageLayoutMode;
}

export const primaryNavigation: NavigationItem[] = [
  { id: "overview", label: "运行总览", icon: Activity, layout: "scene" },
  { id: "providers", label: "供应商", icon: Building2, layout: "fluid" },
  { id: "clients", label: "客户端接入", icon: Cable, layout: "form" },
  { id: "requests", label: "请求记录", icon: ListTree, layout: "fluid" },
  { id: "usage", label: "用量与余额", icon: WalletCards, layout: "fluid" },
  { id: "settings", label: "设置", icon: Settings, layout: "form" },
];

// 暂时隐藏的功能入口；保留路由与页面实现，后续开启时从这里移除。
export const hiddenNavigationIds = new Set<NavigationId>(["usage"]);
export const visibleNavigation = primaryNavigation.filter((item) => !hiddenNavigationIds.has(item.id));
