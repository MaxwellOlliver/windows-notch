import { ClipboardList, Inbox, LayoutGrid, type LucideIcon, Music2, SlidersHorizontal, ToggleRight } from "lucide-react";
import type { TabId } from "../lib/api";

export const TABS: Record<TabId, { label: string; icon: LucideIcon }> = {
  music: { label: "Music", icon: Music2 },
  controls: { label: "Quick controls", icon: ToggleRight },
  mixer: { label: "Volume mixer", icon: SlidersHorizontal },
  clipboard: { label: "Clipboard", icon: ClipboardList },
  shelf: { label: "File shelf", icon: Inbox },
  apps: { label: "Apps", icon: LayoutGrid },
};
