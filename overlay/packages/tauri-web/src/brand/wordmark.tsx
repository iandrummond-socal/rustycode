// A still wordmark for the new-session screen, swapped in for upstream's animated one (vite.config.ts).
// Same props as upstream's NewSessionWordmark so the screen that uses it needs no change.
import type { Accessor } from "solid-js"
import { Logo } from "./logo"

export type LodgerBall = unknown

export function NewSessionWordmark(props: {
  ref: (el: HTMLDivElement) => void
  state?: Accessor<unknown>
  onEvent?: (event: unknown) => void
  play?: boolean
  sound?: () => boolean
}) {
  return (
    <div ref={props.ref} class="flex w-full justify-center select-none">
      <Logo class="h-10 w-auto" />
    </div>
  )
}
