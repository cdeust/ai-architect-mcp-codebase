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
