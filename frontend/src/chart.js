// ---------- pure helpers (unit-tested) ----------
export function linearScale(d0, d1, r0, r1) {
  const span = d1 - d0 || 1;
  return (v) => r0 + ((v - d0) / span) * (r1 - r0);
}

/** "Nice" axis ticks covering [min, max]. */
export function niceTicks(min, max, count = 4) {
  if (!Number.isFinite(min) || !Number.isFinite(max)) return [0, 1];
  if (min === max) {
    max = min + 1;
  }
  const raw = (max - min) / count;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const norm = raw / mag;
  const step = (norm <= 1 ? 1 : norm <= 2 ? 2 : norm <= 5 ? 5 : 10) * mag;
  const start = Math.floor(min / step) * step;
  const ticks = [];
  for (let v = start; v <= max + step * 0.999; v += step) ticks.push(+v.toPrecision(12));
  return ticks;
}

/** Index of the point nearest to pixel x on a chart with n evenly spaced points. */
export function nearestIndex(x, left, width, n) {
  if (n <= 1) return 0;
  const t = (x - left) / width;
  return Math.max(0, Math.min(n - 1, Math.round(t * (n - 1))));
}

/** Contiguous runs of truthy flags → [{from, to}] (inclusive indices). */
export function flagRuns(flags) {
  const runs = [];
  let from = -1;
  flags.forEach((f, i) => {
    if (f && from < 0) from = i;
    if (!f && from >= 0) {
      runs.push({ from, to: i - 1 });
      from = -1;
    }
  });
  if (from >= 0) runs.push({ from, to: flags.length - 1 });
  return runs;
}

// ---------- canvas renderer ----------
const css = (name, fallback) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

/**
 * Draw one or more line series over evenly spaced points.
 * series: [{ values:number[], color?:string, label?:string }]
 * opts:   { flags?:boolean[], format?:(v)=>string, times?:number[], hover?:number|null, min?:number }
 */
export function drawChart(canvas, series, opts = {}) {
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth || 300;
  const h = canvas.clientHeight || 120;
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);

  const pad = { l: 44, r: 8, t: 8, b: 18 };
  const iw = w - pad.l - pad.r;
  const ih = h - pad.t - pad.b;
  const n = Math.max(...series.map((s) => s.values.length), 0);
  const all = series.flatMap((s) => s.values).filter(Number.isFinite);
  const grid = css('--grid', '#243044');
  const muted = css('--muted', '#8b9ab3');
  ctx.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace';
  if (!n || !all.length) {
    ctx.fillStyle = muted;
    ctx.fillText('waiting for data…', pad.l, h / 2);
    return null;
  }
  const lo = opts.min ?? Math.min(0, ...all);
  const ticks = niceTicks(lo, Math.max(...all), 3);
  const y = linearScale(ticks[0], ticks[ticks.length - 1], pad.t + ih, pad.t);
  const x = (i) => pad.l + (n <= 1 ? iw / 2 : (i / (n - 1)) * iw);
  const fmt = opts.format || ((v) => String(v));

  // anomaly bands
  ctx.fillStyle = css('--danger-soft', 'rgba(248,113,113,.16)');
  flagRuns(opts.flags || []).forEach(({ from, to }) => {
    const x0 = x(from) - iw / Math.max(n - 1, 1) / 2;
    const x1 = x(to) + iw / Math.max(n - 1, 1) / 2;
    ctx.fillRect(Math.max(x0, pad.l), pad.t, Math.min(x1, pad.l + iw) - Math.max(x0, pad.l), ih);
  });

  // grid + y labels
  ctx.strokeStyle = grid;
  ctx.fillStyle = muted;
  ctx.lineWidth = 1;
  ctx.textAlign = 'right';
  ticks.forEach((t) => {
    const yy = Math.round(y(t)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(pad.l, yy);
    ctx.lineTo(pad.l + iw, yy);
    ctx.stroke();
    ctx.fillText(fmt(t), pad.l - 6, yy + 3);
  });

  // x labels (first / last)
  if (opts.times?.length) {
    ctx.textAlign = 'left';
    ctx.fillText(opts.times[0], pad.l, h - 4);
    ctx.textAlign = 'right';
    ctx.fillText(opts.times[opts.times.length - 1], pad.l + iw, h - 4);
  }

  // series
  series.forEach((s, si) => {
    ctx.strokeStyle = s.color || css('--accent', '#34d399');
    ctx.lineWidth = 1.6;
    ctx.lineJoin = 'round';
    ctx.beginPath();
    let pen = false;
    s.values.forEach((v, i) => {
      if (!Number.isFinite(v)) {
        pen = false;
        return;
      }
      if (!pen) ctx.moveTo(x(i), y(v));
      else ctx.lineTo(x(i), y(v));
      pen = true;
    });
    ctx.stroke();
    if (si === 0) {
      // mark flagged points
      ctx.fillStyle = css('--danger', '#f87171');
      (opts.flags || []).forEach((f, i) => {
        if (f && Number.isFinite(s.values[i])) {
          ctx.beginPath();
          ctx.arc(x(i), y(s.values[i]), 2.6, 0, Math.PI * 2);
          ctx.fill();
        }
      });
    }
  });

  // hover crosshair
  if (opts.hover != null && opts.hover >= 0 && opts.hover < n) {
    ctx.strokeStyle = muted;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(x(opts.hover), pad.t);
    ctx.lineTo(x(opts.hover), pad.t + ih);
    ctx.stroke();
    ctx.setLineDash([]);
  }
  return { left: pad.l, width: iw, n };
}
