"""Optional local desktop client for the Tuligo native editor. No network listener."""
import argparse
import json
import queue
import subprocess
import sys
import tempfile
import threading
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox, ttk

ROOT = Path(__file__).resolve().parents[1]


class Workbench:
    def __init__(self, root, proc, folder):
        self.root, self.proc, self.folder = root, proc, folder
        self.inbox = queue.Queue()
        self.rev = self.draft = -1
        self.index = None
        root.title("Tuligo   /   网格编辑")
        root.minsize(840, 590)
        root.columnconfigure(0, weight=1)
        root.rowconfigure(1, weight=1)
        bar = ttk.Frame(root, padding=10)
        bar.grid(row=0, column=0, columnspan=2, sticky="ew")
        self.state = ttk.Label(bar, text="Tuligo")
        self.state.pack(side="left", padx=6)
        for label, cmd in [("导出 GLB", "export"), ("保存方案", "save"),
                           ("载入方案", "replay"), ("重做", "redo"), ("撤销", "undo")]:
            ttk.Button(bar, text=label, command=lambda c=cmd: self.action(c)).pack(side="right", padx=3)
        self.canvas = tk.Canvas(root, width=720, height=720, highlightthickness=0, background="#eeeae2")
        self.canvas.grid(row=1, column=0, sticky="nsew")
        self.canvas.bind("<Configure>", lambda event: self.draw())
        side = ttk.Frame(root, padding=(14, 0, 14, 0))
        side.grid(row=1, column=1, sticky="nsew")
        side.rowconfigure(5, weight=1)
        side.columnconfigure(0, weight=1)
        ttk.Label(side, text="图元   /   局部坐标，米，Z 向上").grid(row=0, sticky="w")
        self.part = ttk.Combobox(side, state="readonly", width=36)
        self.part.grid(row=1, sticky="ew", pady=6)
        parts = self.request("list")["primitives"]
        self.part["values"] = [f"{p['primitive']}    {' / '.join(p['names'])}" for p in parts]
        self.part.current(0)
        ttk.Button(side, text="为选中图元新增节点", command=self.new).grid(row=2, sticky="ew")
        ttk.Label(side, text="修改器   /   选择节点可修改参数").grid(row=3, sticky="w", pady=(15, 4))
        self.stack = tk.Listbox(side, height=8, exportselection=False, borderwidth=0,
                                selectbackground="#12665c", activestyle="none")
        self.stack.grid(row=4, sticky="ew")
        self.stack.bind("<<ListboxSelect>>", self.select)
        self.code = tk.Text(side, width=39, height=14, font=("Consolas", 10), wrap="word", padx=6, pady=6)
        self.code.grid(row=5, sticky="nsew", pady=8)
        controls = ttk.Frame(side)
        controls.grid(row=6, sticky="ew")
        ttk.Button(controls, text="应用节点", command=lambda: self.action("apply")).pack(side="left")
        ttk.Button(controls, text="删除节点", command=lambda: self.action("remove")).pack(side="right")
        self.note = ttk.Label(root, text="CPU 造型预览    ·    贴图和最终光照请用 trace 查看", padding=10)
        self.note.grid(row=2, columnspan=2, sticky="w")
        self.refresh()
        self.select()

    def exchange(self, packet):
        self.proc.stdin.write((json.dumps(packet) + "\n").encode())
        self.proc.stdin.flush()
        raw = self.proc.stdout.readline()
        if not raw:
            raise RuntimeError("原生编辑进程已退出")
        return json.loads(raw)

    def request(self, cmd, **fields):
        response = self.exchange(dict(cmd=cmd, **fields))
        if not response["ok"]:
            raise ValueError(response["error"])
        return response["result"]

    def draw(self):
        if hasattr(self, "image"):
            self.canvas.delete("all")
            self.canvas.create_image(self.canvas.winfo_width() / 2, self.canvas.winfo_height() / 2,
                                     image=self.image)

    def refresh(self):
        state = self.request("state")
        if self.rev == state["revision"]:
            return
        self.rev = state["revision"]
        self.nodes = self.request("plan")["nodes"]
        self.state.config(text=f"TULIGO     /     版本 {self.rev}     ·     {state['triangles']:,} 三角面")
        self.stack.delete(0, "end")
        for n in self.nodes:
            self.stack.insert("end", f"  {n['id']}    /    {n['op']}    ·    {n['primitive']}")
        # A remote edit must not overwrite an in-progress local draft.
        if self.draft >= 0 and self.draft != self.rev:
            self.note.config(text="文档已更新。重新选择节点后再提交修改。")
        file = self.folder / "view.png"
        try:
            self.request("preview", path=str(file))
            self.image = tk.PhotoImage(file=str(file))
            self.draw()
        except (tk.TclError, ValueError) as err:
            self.canvas.delete("all")
            if hasattr(self, "image"):
                del self.image
            self.canvas.create_text(220, 100, text=f"预览失败   {err}", width=400)
        finally:
            file.unlink(missing_ok=True)

    def edit(self, node, index):
        self.index, self.draft = index, self.rev
        self.code.delete("1.0", "end")
        self.code.insert("1.0", json.dumps(node, ensure_ascii=False, indent=2))

    def new(self):
        self.stack.selection_clear(0, "end")
        self.edit(dict(id=f"edit_{self.rev + 1}", op="scale", primitive=self.part.current(),
                       factor=[1.1, 1.1, 1]), None)

    def select(self, event=None):
        if not self.nodes:
            self.new()
            return
        chosen = self.stack.curselection()
        idx = chosen[0] if chosen else min(self.index or 0, len(self.nodes) - 1)
        self.stack.selection_set(idx)
        self.stack.see(idx)
        self.edit(self.nodes[idx], idx)

    def action(self, cmd):
        try:
            if cmd in ("export", "save"):
                ext = ".glb" if cmd == "export" else ".json"
                path = filedialog.asksaveasfilename(defaultextension=ext, title="请另存为新文件")
                if path:
                    self.request(cmd, path=path)
                    self.note.config(text=path)
                return
            if cmd == "replay":
                path = filedialog.askopenfilename(filetypes=[("编辑方案", "*.json")])
                if not path:
                    return
                info = self.request("replay", plan=json.loads(Path(path).read_bytes()))
            elif cmd in ("apply", "remove"):
                if self.draft != self.rev:
                    raise ValueError("文档已更新，请重新选择节点")
                if cmd == "remove":
                    if self.index is None:
                        raise ValueError("请先选择要删除的节点")
                    info = self.request(cmd, id=self.nodes[self.index]["id"], if_revision=self.rev)
                else:
                    node = json.loads(self.code.get("1.0", "end"))
                    nodes = list(self.nodes)
                    idx = len(nodes) if self.index is None else self.index
                    nodes[idx:idx + 1] = [node]
                    info = self.request("replay", plan={"nodes": nodes}, if_revision=self.rev)
                    self.index = idx
            else:
                info = self.request(cmd)
            self.refresh()
            self.select()
            self.note.config(text=f"重算 {', '.join(info.get('rebuilt', [])) or '无'}    ·    "
                             f"可撤销 {info['undo']} 步    ·    可重做 {info['redo']} 步")
        except (OSError, ValueError) as err:
            messagebox.showerror("编辑未提交", str(err), parent=self.root)

    def pump(self):
        # Keep the sole native pipe and all Tk calls on this thread.
        try:
            packet = self.inbox.get_nowait()
        except queue.Empty:
            self.root.after(35, self.pump)
            return
        if packet is None:
            self.note.config(text="MCP 已断开，仍可在本地编辑和保存。")
            return
        if isinstance(packet, dict) and packet.get("jsonrpc") == "2.0" and "id" in packet:
            reply = self.exchange(packet)
            print(json.dumps(reply), flush=True)
            if packet.get("method") == "tools/call":
                self.refresh()
        self.root.after(1, self.pump)

    def listen(self):
        for line in sys.stdin.buffer:
            try:
                self.inbox.put(json.loads(line))
            except ValueError:
                continue
        self.inbox.put(None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path, nargs="?")
    parser.add_argument("plan", type=Path, nargs="?")
    parser.add_argument("--mcp", action="store_true", help="Share the desktop session with a stdio MCP client")
    parser.add_argument("--exe", type=Path, default=ROOT / "dist/native/tuligo-native.exe")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="tuligo-edit-") as folder:
        work = Path(folder)
        if args.model is None:
            args.model, args.plan = work / "lamp.glb", ROOT / "examples/edit/lamp.json"
            subprocess.run([args.exe, "model", ROOT / "examples/lamp/model.json", args.model, "--json"],
                           check=True, stdout=subprocess.DEVNULL)
        command = [args.exe, "session", args.model]
        if args.plan:
            command.append(args.plan)
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            root = tk.Tk()
            try:
                ui = Workbench(root, proc, work)
                if args.mcp:
                    threading.Thread(target=ui.listen, daemon=True).start()
                    ui.pump()
                root.mainloop()
            finally:
                proc.stdin.close()


if __name__ == "__main__":
    main()
