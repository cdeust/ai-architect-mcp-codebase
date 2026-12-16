class ParcelVan {
  dispatch(): number { return 1; }
}
class CargoBike {
  dispatch(): number { return 2; }
}
export function queueVan(): number {
  const carrier = new ParcelVan();
  return carrier.dispatch();
}
export function queueBike(): number {
  let carrier = new CargoBike();
  return carrier.dispatch();
}
export function queueSupplied(carrier: { dispatch(): number }): number {
  return carrier.dispatch();
}
export function queueFromFactory(make: () => { dispatch(): number }): number {
  const carrier = make();
  return carrier.dispatch();
}

export function queueParenthesized(): number {
  const carrier = (/* prepare carrier */ (new ParcelVan()));
  return carrier.dispatch();
}
export function queueConditional(fast: boolean): number {
  const carrier = (fast ? new CargoBike() : new ParcelVan());
  return carrier.dispatch();
}
class SpareVan {
  dispatch(): number { return 3; }
}
export function queueShadowed(SpareVan: typeof CargoBike): number {
  const carrier = (new SpareVan());
  return carrier.dispatch();
}
