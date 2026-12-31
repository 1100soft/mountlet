// The tutorial inside the form for adding a remote. It points at one row after the other.

import { element } from "./dom.ts";
import { textButton } from "./form_fields.ts";

export interface TutorialParts {
  dialog: HTMLElement;
  provider: HTMLSelectElement;
  name: HTMLInputElement;
  /** Its choice decides which rows there are. */
  client: HTMLSelectElement;
  create: HTMLButtonElement;
  mountRow: HTMLElement;
  /** The rows for the chosen provider. */
  detailRows(): HTMLElement[];
  skipped?: () => void;
}

export function startFormTutorial({ dialog, provider, name, client, create, mountRow, detailRows, skipped }: TutorialParts): void {
  const rowOf = (control: HTMLElement) => control.closest<HTMLElement>(".settings-row")!;
  const steps = (): Array<[target: HTMLElement, text: string]> => [
    [rowOf(provider), "Choose your storage provider."],
    [rowOf(name), "Give this remote a recognizable name."],
    ...detailRows().filter(row => !row.hidden).map((row): [HTMLElement, string] => [
      row,
      row === rowOf(client) ? "Choose the default client or enter your own OAuth credentials."
        : `Set ${row.querySelector(".settings-label")?.textContent?.toLowerCase() || "the connection details"}.`,
    ]),
    [mountRow, "Choose whether to mount it now."],
    [create, "Create the remote and finish setup."],
  ];
  const coach = element("aside", "tutorial-coach");
  coach.setAttribute("role", "status");
  const progress = element("span", "tutorial-progress");
  const message = element("strong", "tutorial-message");
  const controls = element("div", "tutorial-controls");
  const clearHighlight = () => dialog.querySelectorAll(".tutorial-highlight").forEach(item => item.classList.remove("tutorial-highlight"));
  const stop = () => { clearHighlight(); coach.remove(); };

  let step = 0;
  const show = (wanted: number) => {
    const all = steps();
    step = Math.min(wanted, all.length - 1);
    const [target, text] = all[step];
    clearHighlight();
    target.classList.add("tutorial-highlight");
    progress.textContent = `${step + 1} of ${all.length}`;
    message.textContent = text;
    next.textContent = step === all.length - 1 ? "Got it" : "Next";
    target.scrollIntoView({ block: "nearest" });
  };
  const next = textButton("Next", () => {
    if (step === steps().length - 1) { stop(); create.focus(); return; }
    show(step + 1);
    if (step === 1) name.focus();
  }, "primary tutorial-next");
  controls.append(textButton("Skip tutorial", () => { stop(); skipped?.(); }, "tutorial-skip"), next);
  coach.append(progress, message, controls);
  dialog.prepend(coach);

  provider.addEventListener("change", () => {
    if (!coach.isConnected) return;
    if (step === 0) { show(1); name.focus(); }
    else show(step);
  });
  client.addEventListener("change", () => { if (coach.isConnected) show(step); });
  name.addEventListener("input", () => { if (coach.isConnected && step === 1 && name.value.trim()) show(2); }, { once: true });
  queueMicrotask(() => show(0));
}
