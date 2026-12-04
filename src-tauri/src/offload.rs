// 阻塞 IO 卸载：把文件 IO 从 UI 线程挪到阻塞线程池的唯一入口（守卫规则 32）。
//
// Tauri 对非 async 命令内联执行（tauri-macros 的 body_blocking），wry 在
// WebView2 的 WebResourceRequested 回调里同步调用协议处理器——同步命令的
// 函数体跑在 UI 线程上。任意大小的文件复制 / 读取 / 目录遍历落在同步命令
// 里，执行期间窗口拖不动、全局快捷键不响应、全部 IPC 排队；前端心跳也走
// IPC，卡够久还会触发 lib.rs 看门狗误判并强制重载页面。
//
// 命令壳统一写法（参考 db/media.rs 的 get_image_thumbnail）：
//
//     #[tauri::command]
//     pub async fn save_stash_record(app: AppHandle, ..) -> Result<T, String> {
//         blocking_io(move || save_stash_record_inner(&app, ..)).await
//     }
//
// 原同步实现保持不动（测试与内部调用方继续直调），只有命令壳改 async。
// 守卫规则 32 沿调用图审计全部注册命令可达的文件 IO，新命令同步做 IO
// 会直接红。

/// 在阻塞线程池上执行 `task` 并把结果接回异步命令。task 内的 panic 不会
/// 拖垮运行时：JoinError 转成用户可见的错误串（崩溃记录仍由 panic hook
/// 落盘，与同步实现「panic 即整进程崩溃」相比是净改善）。
pub(crate) async fn blocking_io<T, F>(task: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| format!("后台任务异常终止: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::blocking_io;

    #[test]
    fn blocking_io_returns_value_and_propagates_error() {
        let ok = tauri::async_runtime::block_on(blocking_io(|| Ok::<_, String>(42)));
        assert_eq!(ok, Ok(42));
        let err = tauri::async_runtime::block_on(blocking_io(|| Err::<(), _>("boom".to_string())));
        assert_eq!(err, Err("boom".to_string()));
    }

    #[test]
    fn blocking_io_leaves_the_calling_thread() {
        // 卸载的本质：task 在另一条线程上执行（UI 线程只挂起等待）。
        let caller = std::thread::current().id();
        let worker = tauri::async_runtime::block_on(blocking_io(move || {
            Ok::<_, String>(std::thread::current().id())
        }))
        .unwrap();
        assert_ne!(caller, worker);
    }

    #[test]
    fn blocking_io_turns_task_panic_into_error() {
        let err = tauri::async_runtime::block_on(blocking_io(|| -> Result<(), String> {
            panic!("task panicked");
        }));
        assert!(err.unwrap_err().contains("后台任务异常终止"));
    }
}
