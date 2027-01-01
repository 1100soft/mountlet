// Decides whether the pointer may choose a remote just by being over it.
//
// A card or menu that appears under a resting pointer also gets "pointerenter".
// So hovering counts only after the pointer has moved.

let armed = false;
let lastPointer = { x: Number.NaN, y: Number.NaN };

export const hoverSelects = (): boolean => armed;

/** Ignores the pointer until it moves again. */
export function suppressRemoteHover(): void {
  armed = false;
}

export function armRemoteHover(): void {
  armed = true;
}

document.addEventListener("pointermove", event => {
  if (event.pointerType && event.pointerType !== "mouse") {
    armed = true;
    return;
  }
  const moved = Number.isFinite(lastPointer.x) && (event.clientX !== lastPointer.x || event.clientY !== lastPointer.y);
  lastPointer = { x: event.clientX, y: event.clientY };
  if (moved) armed = true;
});

document.addEventListener("pointerdown", armRemoteHover);
