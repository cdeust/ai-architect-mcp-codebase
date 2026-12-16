class ParcelVan {
  dispatch() { return 1; }
}
class CargoBike {
  dispatch() { return 2; }
}
export function queueVan() {
  const carrier = new ParcelVan();
  return carrier.dispatch();
}
export function queueBike() {
  let carrier = new CargoBike();
  return carrier.dispatch();
}
export function queueSupplied(carrier) {
  return carrier.dispatch();
}
export function queueFromFactory(make) {
  const carrier = make();
  return carrier.dispatch();
}

export function queueParenthesized() {
  const carrier = (/* prepare carrier */ (new ParcelVan()));
  return carrier.dispatch();
}
export function queueConditional(fast) {
  const carrier = (fast ? new CargoBike() : new ParcelVan());
  return carrier.dispatch();
}
class SpareVan {
  dispatch() { return 3; }
}
export function queueShadowed(SpareVan) {
  const carrier = (new SpareVan());
  return carrier.dispatch();
}
