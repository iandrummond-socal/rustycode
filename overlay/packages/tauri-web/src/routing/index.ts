import type { JSX } from "solid-js"
import type { MountedSession } from "@opencode/plugin/gui"
import { TaskRoutingPanel } from "./panel"

export function renderTaskRouting(session: MountedSession): JSX.Element {
  return TaskRoutingPanel({ session })
}
