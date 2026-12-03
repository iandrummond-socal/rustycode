// RustyCode's own logo, swapped in for upstream's `@opencode/ui/logo` at build time (see vite.config.ts).
// A 3x5 pixel font: "rusty" in rust orange, "code" in the theme's own ink.
import { type ComponentProps } from "solid-js"

const GLYPHS: Record<string, string[]> = {
  r: ["110", "101", "110", "101", "101"],
  u: ["101", "101", "101", "101", "111"],
  s: ["011", "100", "010", "001", "110"],
  t: ["111", "010", "010", "010", "010"],
  y: ["101", "101", "010", "010", "010"],
  c: ["011", "100", "100", "100", "011"],
  o: ["111", "101", "101", "101", "111"],
  d: ["110", "101", "101", "101", "110"],
  e: ["111", "100", "110", "100", "111"],
}

const RUST = "#d9561f"

// One path per glyph: a square for every lit cell.
const glyphPath = (letter: string, x0: number, cell: number) =>
  GLYPHS[letter]
    .flatMap((row, y) =>
      [...row].flatMap((on, x) => (on === "1" ? [`M${x0 + x * cell} ${y * cell}h${cell}v${cell}h${-cell}z`] : [])),
    )
    .join("")

export const Mark = (props: { class?: string }) => (
  <svg
    data-component="logo-mark"
    classList={{ [props.class ?? ""]: !!props.class }}
    viewBox="0 0 12 20"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
  >
    <path d={glyphPath("r", 0, 4)} fill={RUST} />
  </svg>
)

export const Splash = (props: Pick<ComponentProps<"svg">, "ref" | "class">) => (
  <svg
    ref={props.ref}
    data-component="logo-splash"
    classList={{ [props.class ?? ""]: !!props.class }}
    viewBox="0 0 60 100"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
  >
    <path d={glyphPath("r", 0, 20)} fill={RUST} />
  </svg>
)

const WORD = "rustycode"
const CELL = 6

export const Logo = (props: { class?: string }) => (
  <svg
    xmlns="http://www.w3.org/2000/svg"
    viewBox={`0 0 ${(WORD.length * 4 - 1) * CELL} ${5 * CELL}`}
    fill="none"
    role="img"
    aria-label="RustyCode"
    classList={{ [props.class ?? ""]: !!props.class }}
  >
    {[...WORD].map((letter, i) => (
      <path d={glyphPath(letter, i * 4 * CELL, CELL)} fill={i < 5 ? RUST : "var(--icon-strong-base)"} />
    ))}
  </svg>
)
