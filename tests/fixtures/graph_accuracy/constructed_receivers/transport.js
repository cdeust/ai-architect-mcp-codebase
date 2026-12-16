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
