// 笔记搜索调度（P2）：150 ms 尾沿防抖 + 单在途请求；旧响应由 App 的序号丢弃。
// 只负责调度，不包含 SQL / 业务语义；可注入计时器便于单测。

export interface NoteSearchSchedulerOptions {
  delayMs?: number;
  setTimer?: (callback: () => void, delayMs: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

export class NoteSearchScheduler {
  private readonly run: (query: string) => Promise<void>;
  private readonly delayMs: number;
  private readonly setTimer: (callback: () => void, delayMs: number) => unknown;
  private readonly clearTimer: (handle: unknown) => void;
  private timer: unknown = null;
  private pending: string | null = null;
  private inFlight: Promise<void> | null = null;

  constructor(run: (query: string) => Promise<void>, options: NoteSearchSchedulerOptions = {}) {
    this.run = run;
    this.delayMs = options.delayMs ?? 150;
    this.setTimer = options.setTimer ?? ((callback, delay) => setTimeout(callback, delay));
    this.clearTimer =
      options.clearTimer ?? ((handle) => {
        if (handle !== null) clearTimeout(handle as ReturnType<typeof setTimeout>);
      });
  }

  /** 输入变化：重置防抖；同一时刻只保留最新查询。 */
  schedule(query: string): void {
    this.cancelTimer();
    this.pending = query;
    this.timer = this.setTimer(() => {
      this.timer = null;
      this.flush();
    }, this.delayMs);
  }

  /** 立即执行（如保存后的刷新）；若已有请求在途，则排队到其结束后执行。 */
  runNow(query: string): Promise<void> {
    this.cancelTimer();
    this.pending = query;
    if (this.inFlight) {
      const current = this.inFlight;
      return current.then(() => {
        if (this.pending !== null) {
          const next = this.pending;
          this.pending = null;
          return this.start(next);
        }
        return Promise.resolve();
      });
    }
    const next = this.pending;
    this.pending = null;
    return this.start(next ?? query);
  }

  /** 取消尚未开始的查询；已发出的请求由调用方的序号负责丢弃。 */
  cancel(): void {
    this.cancelTimer();
    this.pending = null;
  }

  private flush(): void {
    if (this.inFlight || this.pending === null) return;
    const query = this.pending;
    this.pending = null;
    void this.start(query);
  }

  private start(query: string): Promise<void> {
    const run = Promise.resolve(this.run(query)).finally(() => {
      this.inFlight = null;
      if (this.pending !== null) {
        const next = this.pending;
        this.pending = null;
        void this.start(next);
      }
    });
    this.inFlight = run;
    return run;
  }

  private cancelTimer(): void {
    if (this.timer !== null) {
      this.clearTimer(this.timer);
      this.timer = null;
    }
  }
}
