export type TimedLine = { at: number; text: string };

export function parseLrc(lrc: string): TimedLine[] {
  const offset = Number(lrc.match(/\[offset:([+-]?\d+)\]/i)?.[1] ?? 0) / 1000;
  const result: TimedLine[] = [];
  for (const row of lrc.split(/\r?\n/)) {
    const tags = [...row.matchAll(/\[(\d+):(\d{1,2})(?:[.:](\d{1,3}))?\]/g)];
    if (!tags.length) continue;
    const text = row.replace(/\[\d+:\d{1,2}(?:[.:]\d{1,3})?\]/g, "").trim();
    for (const tag of tags) {
      const seconds = Number(tag[2]);
      if (seconds >= 60) continue;
      const fraction = tag[3] ? Number(`0.${tag[3]}`) : 0;
      result.push({ at: Math.max(0, Number(tag[1]) * 60 + seconds + fraction - offset), text });
    }
  }
  result.sort((a, b) => a.at - b.at);
  const merged: TimedLine[] = [];
  for (const line of result) {
    const last = merged[merged.length - 1];
    if (last && last.at === line.at) {
      if (line.text && line.text !== last.text) last.text = [last.text, line.text].filter(Boolean).join("\n");
    } else merged.push({ ...line });
  }
  return merged;
}

export function activeLine(lines: TimedLine[], position: number): number {
  let low = 0, high = lines.length - 1, found = -1;
  while (low <= high) {
    const mid = (low + high) >> 1;
    if (lines[mid].at <= position) { found = mid; low = mid + 1; }
    else high = mid - 1;
  }
  return found;
}
