// "How is this computed?" — an info glyph whose tooltip carries the formula.

export function Hint({ text }: { text: string }) {
  return (
    <span className="hint" title={text} aria-label={text}>
      ⓘ
    </span>
  );
}
