import { useRef, useState } from "react";
import type { CSSProperties, PointerEvent } from "react";

type Props = { value: number; disabled: boolean; onChange: (percent: number) => void };
export default function VolumeSlider({ value, disabled, onChange }: Props) {
  const [draft, setDraft] = useState<number | null>(null);
  const [pointer, setPointer] = useState(false);
  const active = useRef<number | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const last = useRef<number | null>(null);
  const displayed = Math.max(0, Math.min(100, disabled ? value : draft ?? value));
  function update(e: PointerEvent<HTMLDivElement>) {
    const rect = e.currentTarget.getBoundingClientRect();
    const n = Math.round(100 * Math.max(0, Math.min(1, (e.clientX - rect.left - 6.5) / Math.max(1, rect.width - 13))));
    if (last.current === n) return;
    last.current = n;
    setDraft(n);
    onChange(n);
  }
  function end() { active.current = null; last.current = null; setDraft(null); }
  return (
    <div className="live-volume" style={{ "--volume-fill": `${displayed}%` } as CSSProperties}
      data-disabled={disabled}
      onPointerDown={e => {
        if (disabled || e.button !== 0 || active.current !== null) return;
        e.preventDefault(); setPointer(true); input.current?.focus({ preventScroll: true });
        active.current = e.pointerId; e.currentTarget.setPointerCapture(e.pointerId); update(e);
      }}
      onPointerMove={e => { if (!disabled && active.current === e.pointerId) update(e); }}
      onPointerUp={e => { if (active.current === e.pointerId) { if (!disabled) update(e); end(); } }}
      onPointerCancel={end} onLostPointerCapture={end}>
      <input ref={input} type="range" min={0} max={100} step={1} className="live-volume-input"
        aria-label="iPhone volume" aria-valuetext={`${Math.round(displayed)} percent`}
        value={Math.round(displayed)} disabled={disabled} data-pointer={pointer}
        onKeyDown={() => { setPointer(false); end(); }} onBlur={() => { setPointer(false); end(); }}
        onChange={e => onChange(Number(e.currentTarget.value))} />
      <span className="live-volume-visual" aria-hidden="true"><span className="live-volume-fill"/><span className="live-volume-thumb"/></span>
    </div>
  );
}
