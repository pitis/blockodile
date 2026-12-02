/**
 * The fastest of up to three runs, in ms. One slow run under load (a GC pause, a busy CPU while
 * turbo builds in parallel) is noise; a quadratic regression is slow every time.
 */
export function fastestMs(run: () => void): number {
  let best = Infinity;
  for (let i = 0; i < 3 && best >= 250; i++) {
    const started = performance.now();
    run();
    best = Math.min(best, performance.now() - started);
  }
  return best;
}
