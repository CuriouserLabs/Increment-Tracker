// An epic's colour: Jira's epic colour when it has one, else one the app
// picked so that epics shown together differ. Shown as a small dot beside
// an epic, or fed to a bar through the `--epic` CSS variable.

import type { CSSProperties } from "react";

import { useEpicColors } from "@/api/queries";
import { useUiStore } from "@/store/ui";

/** Looks up epic colours for the increment in view. */
export function useEpicColor(): (epicKey: string | null | undefined) => string | undefined {
  const incrementId = useUiStore((s) => s.incrementId);
  const { data } = useEpicColors(incrementId);
  return (epicKey) => (epicKey ? data?.[epicKey] : undefined);
}

/** Style that hands an epic's colour to CSS as `--epic`. */
export function epicStyle(color: string | undefined, style?: CSSProperties): CSSProperties | undefined {
  return color ? ({ ...style, "--epic": color } as CSSProperties) : style;
}

interface Props {
  epicKey: string | null | undefined;
  title?: string;
}

export function EpicDot({ epicKey, title }: Props) {
  const color = useEpicColor()(epicKey);
  if (!color) return null;
  return <span className="epic-dot" style={{ background: color }} title={title ?? epicKey ?? undefined} aria-hidden />;
}
