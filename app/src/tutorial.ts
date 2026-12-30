// The tutorial for adding the first remote. It points at the add button until the user
// has added a remote or skips it.

import { dismissContextMenu } from "./context_menu.ts";
import { element } from "./dom.ts";

const SEEN_KEY = "mountlet-add-remote-tutorial-seen";
let active = false;

export const tutorialIsActive = (): boolean => active;
export const tutorialWasSeen = (): boolean => Boolean(localStorage.getItem(SEEN_KEY));

/** `addRemote` opens the form directly if the page has no add button. */
export function startTutorial(addRemote: () => void): void {
  dismissContextMenu();
  active = true;
  document.querySelector(".tutorial-overlay")?.remove();
  const add = document.querySelector<HTMLButtonElement>('[data-tutorial="add-remote"]');
  if (!add) { addRemote(); return; }
  add.classList.add("tutorial-highlight");
  const overlay = element("aside", "tutorial-overlay");
  overlay.setAttribute("role", "status");
  overlay.append(element("strong", "", "Start by adding a remote."));
  const skip = element("button", "tutorial-skip", "Skip tutorial");
  skip.type = "button";
  skip.addEventListener("click", finishTutorial);
  overlay.append(skip);
  document.body.append(overlay);
  add.focus();
}

/** Takes the pointer to the add button away while the form is open. */
export function hideTutorial(): void {
  document.querySelector(".tutorial-overlay")?.remove();
  document.querySelectorAll(".tutorial-highlight").forEach(item => item.classList.remove("tutorial-highlight"));
}

export function finishTutorial(): void {
  active = false;
  localStorage.setItem(SEEN_KEY, "true");
  hideTutorial();
}
