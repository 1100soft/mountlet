// The list of files in the shown folder. Only the visible rows exist on the page, so
// that a folder with thousands of files stays fast.

import { element } from "./dom.ts";
import { metricsAt } from "./geometry.ts";
import { fileIcon } from "./icons.ts";
import { formatBytes, type FileEntry } from "./model.ts";
import { preferences } from "./settings_state.ts";
import { fileViewportBudget } from "./window_size.ts";

/** What the owner of the list does about the user's actions. */
export interface FileListActions {
  chosen(entry: FileEntry): void;
  selectionChanged(): void;
  open(entry: FileEntry): void;
  /** Resolves to false if the file keeps its name. */
  rename(entry: FileEntry, name: string): Promise<boolean>;
  menu(event: MouseEvent, entry: FileEntry): void;
  dragStarted(entries: readonly FileEntry[], event: DragEvent): void;
  dragEnded(): void;
}

export class VirtualFileList {
  private readonly canvas = element("div", "file-canvas");
  private entries: readonly FileEntry[] = [];
  /** The row that the keyboard moves from. */
  private selected = 0;
  private selectedIndexes = new Set<number>();
  /** The other end of a selection made with Shift. */
  private anchor = 0;
  private rowHeight = 36;
  private renamingPath = "";

  constructor(private readonly viewport: HTMLElement, private readonly actions: FileListActions) {
    viewport.append(this.canvas);
    viewport.addEventListener("scroll", () => this.paint());
    new ResizeObserver(() => this.paint()).observe(viewport);
  }

  /** `selectedIndex` counts only if `selectedPath` is not in the folder any more. */
  setEntries(entries: readonly FileEntry[], selectedIndex = 0, selectedPath = "", reveal = false, selectedPaths?: ReadonlySet<string>): void {
    this.entries = entries;
    let selected = Math.min(Math.max(selectedIndex, 0), Math.max(0, entries.length - 1));
    if (selectedPath && entries[selected]?.path !== selectedPath) selected = entries.findIndex(entry => entry.path === selectedPath);
    this.selected = Math.max(selected, 0);
    this.selectedIndexes = new Set<number>();
    if (selectedPaths) entries.forEach((entry, index) => {
      if (selectedPaths.has(entry.path)) this.selectedIndexes.add(index);
    });
    if (!this.selectedIndexes.size && entries.length) this.selectedIndexes.add(this.selected);
    this.anchor = this.selected;
    if (reveal) this.revealSelection();
    this.paint();
  }

  /** An index outside the list means its first or last file. */
  select(index: number, extend = false, toggle = false): void {
    if (!this.entries.length) return;
    index = Math.min(Math.max(index, 0), this.entries.length - 1);
    this.selected = index;
    if (extend) {
      this.selectedIndexes.clear();
      for (let value = Math.min(this.anchor, index); value <= Math.max(this.anchor, index); value += 1) this.selectedIndexes.add(value);
    } else if (toggle) {
      if (this.selectedIndexes.has(index) && this.selectedIndexes.size > 1) this.selectedIndexes.delete(index);
      else this.selectedIndexes.add(index);
      this.anchor = index;
    } else {
      this.selectedIndexes = new Set([index]);
      this.anchor = index;
    }
    this.actions.chosen(this.entries[index]);
    this.revealSelection();
    this.paint();
  }

  private revealSelection(): void {
    const top = this.selected * this.rowHeight;
    if (top < this.viewport.scrollTop) this.viewport.scrollTop = top;
    if (top + this.rowHeight > this.viewport.scrollTop + this.viewport.clientHeight) this.viewport.scrollTop = top + this.rowHeight - this.viewport.clientHeight;
  }

  current(): FileEntry | undefined { return this.entries[this.selected]; }
  selectedEntries(): FileEntry[] { return [...this.selectedIndexes].sort((a, b) => a - b).map(index => this.entries[index]).filter(Boolean); }
  selectAll(): void {
    this.selectedIndexes = new Set(this.entries.map((_, index) => index));
    this.paint();
  }
  currentIndex(): number { return this.selected; }
  pageSize(): number { return Math.max(1, Math.floor(this.viewport.clientHeight / this.rowHeight)); }
  focus(): void { this.viewport.focus({ preventScroll: true }); }

  renameCurrent(): void {
    const current = this.current();
    if (!current) return;
    this.renamingPath = current.path;
    this.paint();
    queueMicrotask(() => {
      const input = this.canvas.querySelector<HTMLInputElement>(".file-rename-input");
      if (!input) return;
      input.focus();
      const dot = current.isDir ? -1 : current.name.lastIndexOf(".");
      input.setSelectionRange(0, dot > 0 ? dot : current.name.length);
    });
  }

  paint(): void {
    this.rowHeight = metricsAt(preferences.zoomStep).fileRow;
    // Before the first layout the list has no height of its own.
    const measured = Math.max(this.viewport.clientHeight, this.viewport.getBoundingClientRect().height);
    const height = measured > 1 ? measured : Math.max(fileViewportBudget(), 1);
    this.viewport.style.minHeight = "";
    const start = Math.max(0, Math.floor(this.viewport.scrollTop / this.rowHeight) - 2);
    const end = Math.min(this.entries.length, start + Math.ceil(height / this.rowHeight) + 4);
    this.canvas.style.height = `${this.entries.length * this.rowHeight}px`;
    this.canvas.replaceChildren(...this.entries.slice(start, end).map((entry, offset) => this.row(entry, start + offset)));
    this.actions.selectionChanged();
  }

  private row(entry: FileEntry, index: number): HTMLElement {
    const selected = this.selectedIndexes.has(index);
    const row = element("div", `file-row${selected ? " selected" : ""}`);
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(selected));
    row.draggable = preferences.integratedFileEdits;
    row.style.height = `${this.rowHeight}px`;
    row.style.transform = `translateY(${index * this.rowHeight}px)`;
    row.dataset.index = String(index);
    row.dataset.entryPath = entry.path;
    row.dataset.entryDirectory = String(entry.isDir);
    const name = element("span", "file-name");
    name.append(fileIcon(entry), entry.path === this.renamingPath ? this.renameField(entry) : element("span", "file-name-text", entry.name));
    row.append(name, element("span", "file-size", entry.isDir ? "" : formatBytes(entry.size)), element("span", "file-modified", entry.modified));
    row.addEventListener("click", event => this.select(index, event.shiftKey, event.ctrlKey || event.metaKey));
    row.addEventListener("dblclick", () => this.actions.open(entry));
    row.addEventListener("dragstart", event => {
      if (!preferences.integratedFileEdits || !event.dataTransfer) { event.preventDefault(); return; }
      if (!this.selectedIndexes.has(index)) this.select(index);
      this.actions.dragStarted(this.selectedEntries(), event);
    });
    row.addEventListener("dragend", () => this.actions.dragEnded());
    row.addEventListener("contextmenu", event => {
      if (!this.selectedIndexes.has(index)) this.select(index);
      this.actions.menu(event, entry);
    });
    return row;
  }

  private renameField(entry: FileEntry): HTMLInputElement {
    const input = element("input", "file-rename-input");
    input.value = entry.name;
    // Enter removes the field, which then also loses the focus.
    let finished = false;
    const finish = async (save: boolean) => {
      if (finished) return;
      finished = true;
      this.renamingPath = "";
      const name = input.value.trim();
      const renamed = save && name && name !== entry.name && await this.actions.rename(entry, name);
      if (!renamed) this.paint();
    };
    input.addEventListener("keydown", event => {
      event.stopPropagation();
      if (event.key === "Enter") { void finish(true); event.preventDefault(); }
      if (event.key === "Escape") { void finish(false); event.preventDefault(); }
    });
    input.addEventListener("blur", () => void finish(true));
    return input;
  }
}
