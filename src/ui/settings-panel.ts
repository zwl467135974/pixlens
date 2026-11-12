/** 设置面板：缓存上限 / 默认排序 / 主题 / 系统关联 / 自动更新（doc/05 M7） */
import { listen } from "@tauri-apps/api/event";
import { ipc, type AppSettings, type AssocStatus, type UpdateCheck } from "../ipc";

export class SettingsPanel {
  private root: HTMLElement;

  constructor(
    container: HTMLElement,
    private onApply: (s: AppSettings) => void,
  ) {
    const root = document.createElement("div");
    root.id = "settings-panel";
    root.className = "hidden";
    root.innerHTML = `
      <div class="bp-head"><span>设置</span><button id="sp-close" title="关闭">✕</button></div>
      <div class="ep-sec">
        <div class="ep-title">版本</div>
        <div class="sp-ver-row">
          <span>当前版本 <b id="sp-ver">…</b></span>
          <button id="sp-check" class="sp-btn">检查更新</button>
        </div>
        <label class="sp-checkrow"><input type="checkbox" id="sp-autoupd"/> 启动时自动检查更新（联网访问 Gitee，默认关）</label>
        <div id="sp-update" class="hidden"></div>
      </div>
      <div class="ep-sec">
        <div class="ep-title">磁盘缓存上限</div>
        <label class="ep-slider"><select id="sp-cache">
          <option value="256">256 MB</option>
          <option value="512">512 MB</option>
          <option value="1024" selected>1 GB（默认）</option>
          <option value="2048">2 GB</option>
          <option value="4096">4 GB</option>
          <option value="8192">8 GB</option>
        </select></label>
        <div class="ep-dim">缩略图与查看器预览缓存（%LOCALAPPDATA%\\com.pixlens.app\\thumbs），修改即时生效</div>
      </div>
      <div class="ep-sec">
        <div class="ep-title">默认排序</div>
        <label class="ep-slider"><select id="sp-sort">
          <option value="name" selected>文件名（自然序）</option>
          <option value="mtime">修改时间</option>
          <option value="size">大小</option>
          <option value="type">类型</option>
        </select></label>
      </div>
      <div class="ep-sec">
        <div class="ep-title">主题</div>
        <label class="ep-slider"><select id="sp-theme">
          <option value="dark" selected>深色</option>
          <option value="light">浅色</option>
        </select></label>
      </div>
      <div class="ep-sec">
        <div class="ep-title">默认看图软件</div>
        <div class="ep-dim" id="sp-assoc-state">检查中…</div>
        <div class="sp-assoc-btns">
          <button id="sp-assoc-register" class="sp-btn">注册为看图候选</button>
          <button id="sp-assoc-default" class="sp-btn">设为默认…</button>
          <button id="sp-assoc-remove" class="sp-btn">取消注册并还原</button>
        </div>
        <div class="ep-dim">注册后 PixLens 出现在所有图片格式（含 PSD / RAW，33 种）的"打开方式"与系统"默认应用"列表。Windows 10/11 规定默认应用需在系统设置中确认——点"设为默认…"跳转后选择 PixLens 即可；取消注册会还原全部改动。</div>
      </div>
      <div id="sp-status" class="ep-dim"></div>`;
    container.appendChild(root);
    this.root = root;
    root.querySelector("#sp-close")!.addEventListener("click", () => this.close());
    for (const id of ["#sp-cache", "#sp-sort", "#sp-theme"]) {
      root.querySelector(id)!.addEventListener("change", () => void this.save());
    }
    root.querySelector("#sp-assoc-register")!.addEventListener("click", () => void this.assocAction("register"));
    root.querySelector("#sp-assoc-default")!.addEventListener("click", () => void ipc.openDefaultApps());
    root.querySelector("#sp-assoc-remove")!.addEventListener("click", () => void this.assocAction("unregister"));
    root.querySelector("#sp-check")!.addEventListener("click", () => void this.checkUpdate());
    root.querySelector("#sp-autoupd")!.addEventListener("change", () => void this.save());
    // 下载进度（事件来自 Rust download_update）
    void listen<{ pct: number }>("update-progress", (ev) => this.onProgress(ev.payload.pct));
  }

  // ── 自动更新 ─────────────────────────────

  private downloading = false;

  private updateBox(): HTMLElement {
    return this.root.querySelector("#sp-update") as HTMLElement;
  }

  private async checkUpdate(): Promise<void> {
    const btn = this.root.querySelector("#sp-check") as HTMLButtonElement;
    const box = this.updateBox();
    btn.disabled = true;
    box.classList.remove("hidden");
    box.textContent = "检查中…";
    try {
      const r: UpdateCheck = await ipc.checkUpdate();
      if (!r.latest) {
        box.innerHTML = `<span class="ep-dim">已是最新版本 ✓</span>`;
      } else {
        const notes = (r.notes ?? "").slice(0, 400).replace(/[<>&]/g, (c) => ({ "<": "&lt;", ">": "&gt;", "&": "&amp;" }[c] as string));
        box.innerHTML = `
          <div class="sp-upd-title">发现新版本 v${r.latest}（当前 v${r.current}）</div>
          <pre class="sp-upd-notes">${notes}</pre>
          <div class="sp-assoc-btns">
            <button id="sp-upd-dl" class="sp-btn">下载并安装</button>
            <button id="sp-upd-page" class="sp-btn">查看发布页</button>
          </div>
          <div class="ep-dim" id="sp-upd-state"></div>
          <div class="sp-progress hidden"><div class="sp-progress-bar"></div></div>`;
        box.querySelector("#sp-upd-dl")!.addEventListener("click", () => void this.doDownload(r));
        box.querySelector("#sp-upd-page")!.addEventListener("click", () =>
          void ipc.openPath("https://gitee.com/wyler_admin/pixlens/releases"),
        );
      }
    } catch (e) {
      box.innerHTML = `<span class="sp-upd-err">检查失败：${e}</span>`;
    } finally {
      btn.disabled = false;
    }
  }

  private async doDownload(r: UpdateCheck): Promise<void> {
    if (this.downloading) return;
    this.downloading = true;
    const dlBtn = this.root.querySelector("#sp-upd-dl") as HTMLButtonElement | null;
    if (dlBtn) dlBtn.disabled = true;
    const state = this.root.querySelector("#sp-upd-state") as HTMLElement;
    const bar = this.root.querySelector(".sp-progress") as HTMLElement;
    bar?.classList.remove("hidden");
    state.textContent = "下载中 0%";
    try {
      const path = await ipc.downloadUpdate(r.downloadUrl!, r.size ?? 0, r.latest!);
      bar?.classList.add("hidden");
      state.innerHTML = `下载完成 ✓ <button id="sp-upd-inst" class="sp-btn">立即安装</button><span class="ep-dim">（将关闭当前应用并启动安装向导）</span>`;
      this.root.querySelector("#sp-upd-inst")!.addEventListener("click", () => {
        state.textContent = "正在启动安装器…";
        void ipc.installUpdate(path);
      });
    } catch (e) {
      bar?.classList.add("hidden");
      if (dlBtn) dlBtn.disabled = false;
      state.textContent = `下载失败：${e}`;
    } finally {
      this.downloading = false;
    }
  }

  private onProgress(pct: number): void {
    const bar = this.root.querySelector(".sp-progress-bar") as HTMLElement | null;
    const state = this.root.querySelector("#sp-upd-state") as HTMLElement | null;
    if (bar) bar.style.width = `${Math.min(100, pct).toFixed(0)}%`;
    if (state) state.textContent = `下载中 ${pct.toFixed(0)}%`;
  }

  private async assocAction(kind: "register" | "unregister"): Promise<void> {
    const status = this.root.querySelector("#sp-assoc-state") as HTMLElement;
    const err = this.root.querySelector("#sp-status") as HTMLElement;
    status.textContent = kind === "register" ? "注册中…" : "还原中…";
    try {
      if (kind === "register") await ipc.assocRegister();
      else await ipc.assocUnregister();
      err.textContent = "";
      await this.refreshAssoc();
    } catch (e) {
      status.textContent = "操作失败";
      err.textContent = `关联操作失败：${e}`;
    }
  }

  private async refreshAssoc(): Promise<void> {
    const state = this.root.querySelector("#sp-assoc-state") as HTMLElement;
    const registerBtn = this.root.querySelector("#sp-assoc-register") as HTMLButtonElement;
    const defaultBtn = this.root.querySelector("#sp-assoc-default") as HTMLButtonElement;
    const removeBtn = this.root.querySelector("#sp-assoc-remove") as HTMLButtonElement;
    let s: AssocStatus | null = null;
    try { s = await ipc.assocStatus(); } catch { /* 保持按钮可用兜底 */ }
    if (!s) { state.textContent = "状态不可用"; return; }
    if (s.registered) {
      const n = s.defaultFor.length;
      state.textContent = n > 0
        ? `已注册候选 · ${n} 个格式已是系统默认（${s.defaultFor.slice(0, 6).join("、")}${n > 6 ? " 等" : ""}）`
        : "已注册为候选（在系统设置中可一键设为默认）";
    } else {
      state.textContent = "未注册——双击图片仍由系统原看图软件打开";
    }
    registerBtn.disabled = s.registered;
    defaultBtn.disabled = !s.registered;
    removeBtn.disabled = !s.registered;
  }

  /** 打开面板并直接执行更新检查（启动自动检查提示的入口） */
  async openWithUpdateCheck(): Promise<void> {
    this.open();
    await this.checkUpdate();
  }

  async open(): Promise<void> {
    try {
      const s = await ipc.getSettings();
      (this.root.querySelector("#sp-cache") as HTMLSelectElement).value = String(s.cacheLimitMb);
      (this.root.querySelector("#sp-sort") as HTMLSelectElement).value = s.defaultSort;
      (this.root.querySelector("#sp-theme") as HTMLSelectElement).value = s.theme;
      (this.root.querySelector("#sp-autoupd") as HTMLInputElement).checked = s.autoCheckUpdate;
    } catch {
      /* 默认值兜底 */
    }
    try {
      (this.root.querySelector("#sp-ver") as HTMLElement).textContent = `v${await ipc.appVersion()}`;
    } catch {
      /* 版本显示失败不阻断 */
    }
    void this.refreshAssoc();
    this.root.classList.remove("hidden");
    requestAnimationFrame(() => this.root.classList.add("in"));
  }

  close(): void {
    this.root.classList.remove("in");
    window.setTimeout(() => this.root.classList.add("hidden"), 260);
  }

  private async save(): Promise<void> {
    const s: AppSettings = {
      cacheLimitMb: Number((this.root.querySelector("#sp-cache") as HTMLSelectElement).value),
      defaultSort: (this.root.querySelector("#sp-sort") as HTMLSelectElement).value,
      theme: (this.root.querySelector("#sp-theme") as HTMLSelectElement).value,
      autoCheckUpdate: (this.root.querySelector("#sp-autoupd") as HTMLInputElement).checked,
      // tileSize 不经此保存：单一写入口是 remember_tile_size
    };
    try {
      const sizeMb = await ipc.setSettings(s);
      (this.root.querySelector("#sp-status") as HTMLElement).textContent =
        `已保存（当前缓存 ${sizeMb.toFixed(0)} MB）`;
      this.onApply(s);
    } catch (e) {
      (this.root.querySelector("#sp-status") as HTMLElement).textContent = `保存失败：${e}`;
    }
  }
}
