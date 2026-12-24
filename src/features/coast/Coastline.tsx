// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { bytes, day, many, stamp } from "@/lib/format";
import type { Level, SnapInfo } from "@/lib/ipc";
import { coast, nearest, walk } from "./geometry";

function describe(s: SnapInfo) {
  const files = `${many(s.files, "file")}, ${bytes(s.bytes)}`;
  return `${stamp(s.time)}. ${files}${s.missed ? `, ${many(s.missed, "file")} missing` : ""}`;
}

export function Coastline({
  snaps,
  chosen,
  onChoose,
  level,
  low,
  grow,
}: {
  snaps: SnapInfo[];
  chosen: string | undefined;
  onChoose: (id: string) => void;
  level: Level;
  /** Taller when there is room for it. */
  grow?: boolean;
  /** Leaves more room for what is underneath. */
  low?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(0);
  const height = grow ? Math.round(Math.min(Math.max(room * 0.15, 132), 216)) : low ? 112 : 132;
  const [left, setLeft] = useState(0);
  const [hover, setHover] = useState<number | null>(null);
  const [now] = useState(Date.now);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setRoom(el.clientWidth));
    o.observe(el);
    setRoom(el.clientWidth);
    return () => o.disconnect();
  }, []);

  const shore = useMemo(
    () => coast(snaps, Math.max(now, snaps.at(-1)?.time ?? 0), height, room),
    [snaps, now, height, room],
  );
  const sea = height - 26;
  const at = snaps.findIndex((s) => s.id === chosen);
  const index = at < 0 ? snaps.length - 1 : at;
  const lamp = shore.posts[index];
  const first = shore.posts[0];
  const shown = shore.posts[hover ?? index];

  // Start at today, and keep the chosen snapshot in sight.
  // biome-ignore lint/correctness/useExhaustiveDependencies: only when the shore or the choice changes
  useEffect(() => {
    const el = box.current;
    if (!el || !lamp) return;
    if (index === snaps.length - 1) el.scrollLeft = el.scrollWidth;
    else if (lamp.x < el.scrollLeft + 60) el.scrollLeft = lamp.x - 60;
    else if (lamp.x > el.scrollLeft + el.clientWidth - 60) el.scrollLeft = lamp.x - el.clientWidth + 60;
  }, [index, shore.width]);

  const inView = shore.posts.filter((p) => p.x > left - 100 && p.x < left + room + 100);

  return (
    <div>
      <p className="flex h-[20px] justify-between gap-4 text-small" aria-hidden>
        <span className="truncate text-dim">{shown ? describe(shown.snap) : ""}</span>
        <span className="shrink-0 text-dim">{many(snaps.length, "snapshot")}</span>
      </p>
      <div
        ref={box}
        role="slider"
        tabIndex={0}
        aria-label="Snapshots, oldest to newest"
        aria-valuemin={1}
        aria-valuemax={snaps.length}
        aria-valuenow={index + 1}
        aria-valuetext={snaps[index] ? describe(snaps[index]) : "None"}
        className="relative overflow-x-auto overflow-y-hidden"
        onScroll={(e) => setLeft(e.currentTarget.scrollLeft)}
        onKeyDown={(e) => {
          const to = walk(e.key, index, snaps.length);
          const snap = to === null ? undefined : snaps[to];
          if (!snap) return;
          e.preventDefault();
          onChoose(snap.id);
        }}
        onPointerLeave={() => setHover(null)}
        onPointerMove={(e) => {
          const x = e.clientX - e.currentTarget.getBoundingClientRect().left + e.currentTarget.scrollLeft;
          setHover(shore.posts.length ? nearest(shore.posts, x) : null);
        }}
        onClick={(e) => {
          const x = e.clientX - e.currentTarget.getBoundingClientRect().left + e.currentTarget.scrollLeft;
          const snap = shore.posts[nearest(shore.posts, x)]?.snap;
          if (snap) onChoose(snap.id);
        }}
      >
        <svg width={shore.width} height={height} className="block" aria-hidden>
          <rect x="0" y={sea} width={shore.width} height={26} className="fill-sunk" />
          {shore.water
            .filter((w) => w.to - w.from > 64)
            .map((w) => (
              <text
                key={w.from}
                x={(w.from + w.to) / 2}
                y={sea - 7}
                textAnchor="middle"
                className="fill-dim text-small"
              >
                {many(w.days, "day")} without
              </text>
            ))}
          {first && first.x > 260 && (
            <text x={first.x - 34} y={sea - 7} textAnchor="end" className="fill-dim text-small">
              History starts {day(first.snap.time)}
            </text>
          )}
          {shore.land.map((d) => (
            <path key={d} d={d} className="fill-land" />
          ))}
          {inView.map((p) => (
            <g key={p.snap.id} transform={`translate(${p.x} ${p.y})`}>
              <line y1="-9" y2="0" className="stroke-chalk" strokeWidth="1.5" />
              {p.snap.missed ? (
                <circle cy="-11" r="3" className="fill-page stroke-chalk" strokeWidth="1.5" />
              ) : (
                <circle cy="-11" r="3" className="fill-chalk" />
              )}
            </g>
          ))}
          {hover !== null && shown && shown !== lamp && (
            <circle cx={shown.x} cy={shown.y - 11} r="6" className="fill-none stroke-chalk" strokeWidth="1.5" />
          )}
          {lamp && (
            <g transform={`translate(${lamp.x} ${lamp.y})`}>
              <line y1="-14" y2={sea - lamp.y} className="stroke-chalk" strokeWidth="2" />
              <rect
                x="-6"
                y="-19"
                width="12"
                height="12"
                rx="1.5"
                className="fill-lamp stroke-chalk"
                strokeWidth="1.5"
              />
            </g>
          )}
          <Lighthouse x={shore.now} sea={sea} level={level} />
          {shore.months.map((m) => (
            <text key={m.x} x={m.x} y={height - 8} className="fill-dim text-small">
              {m.label}
            </text>
          ))}
          <text x={shore.now} y={height - 8} textAnchor="middle" className="fill-chalk text-small">
            Now
          </text>
        </svg>
      </div>
    </div>
  );
}

export function Lighthouse({ x, sea, level }: { x: number; sea: number; level: Level }) {
  const lit = level === "good" || level === "waiting";
  return (
    <g transform={`translate(${x} ${sea - 16})`}>
      <path d="M-18 16C-14 4-8 0 0 0S14 4 18 16Z" className="fill-land" />
      <path d="M-7 0-4.5-38H4.5L7 0Z" className="fill-chalk" />
      <path d="M-6.2-12-5.4-24H5.4L6.2-12Z" className="fill-land" />
      <rect x="-7.5" y="-41" width="15" height="3" className="fill-chalk" />
      <rect
        x="-4.5"
        y="-51"
        width="9"
        height="10"
        strokeWidth="1.5"
        className={
          level === "trouble"
            ? "fill-port stroke-chalk"
            : lit
              ? "kindle fill-lamp stroke-chalk"
              : "fill-page stroke-chalk"
        }
      />
      <path d="M-6.5-51 0-57 6.5-51Z" className="fill-chalk" />
    </g>
  );
}
