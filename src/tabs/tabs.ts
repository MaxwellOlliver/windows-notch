import { ClipboardList, Droplet, Inbox, LayoutGrid, Music2, SlidersHorizontal, ToggleRight } from "lucide-react";
import type { TabId } from "../lib/api";
import { DiscordIcon } from "../lib/DiscordIcon";
import type { Icon } from "../lib/ui";

export const TABS: Record<TabId, { label: string; icon: Icon }> = {
  music: { label: "Music", icon: Music2 },
  controls: { label: "Quick controls", icon: ToggleRight },
  mixer: { label: "Volume mixer", icon: SlidersHorizontal },
  clipboard: { label: "Clipboard", icon: ClipboardList },
  shelf: { label: "File shelf", icon: Inbox },
  discord: { label: "Discord", icon: DiscordIcon },
  apps: { label: "Apps", icon: LayoutGrid },
  water: { label: "Drink water", icon: Droplet },
};
