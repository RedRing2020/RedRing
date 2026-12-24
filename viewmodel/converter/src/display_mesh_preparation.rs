//! 表示用の三角形を、画面を止めずに作る処理
//!
//! 表示用の三角形を、B-rep ごとに別のスレッドに並べて作り、B-rep の置き場に残す。始めた側は、進み具合と結果を待たずに
//! 問い合わせ、取り消しを頼む。

#[cfg(test)]
mod tests;

use std::convert::Infallible;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use application::background_task::{BackgroundTask, TaskContext, TaskFailure, TaskOutcome};
use application::product_shape::DisplayMeshWork;

/// 表示用の三角形を作るスレッドが終わったかを確かめる間隔
const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(5);

/// 別のスレッドで行っている、表示用の三角形の作成
///
/// 結果を受け取らずに手放すと、取り消しを頼む。
pub struct DisplayMeshPreparation {
    task: BackgroundTask<(), Infallible, f32>,
    /// 三角形を作る仕事（取り消しを頼むときに、すぐ止める）
    work: Arc<DisplayMeshWork>,
}

/// 表示用の三角形の作成の結果
#[derive(Debug, PartialEq, Eq)]
pub enum DisplayMeshPreparationOutcome {
    /// すべての B-rep の三角形を作り終えた
    Prepared,
    /// 取り消しを頼まれて止めた
    Cancelled,
}

impl DisplayMeshPreparation {
    /// 仕事 `work` の表示用の三角形の作成を、別のスレッドで始める
    ///
    /// スレッドを作れなければ、今のスレッドで終わりまで行う（結果の受け取り方は同じ）。
    pub(crate) fn start(work: DisplayMeshWork) -> Self {
        let work = Arc::new(work);
        let running = Arc::clone(&work);
        let run = move |context: &TaskContext<f32>| {
            triangulate_display_meshes(&running, context, DisplayMeshWork::finished_fraction)
        };
        let task = BackgroundTask::spawn("display-mesh-preparation", run).unwrap_or_else(|error| {
            tracing::warn!("building display meshes on the current thread: {error}");
            BackgroundTask::run_on_current_thread(error.into_work())
        });
        Self { task, work }
    }

    /// 三角形を作り終えた割合（0 から 1。まだ知らせていなければ `None`）
    pub fn progress(&self) -> Option<f32> {
        self.task.progress()
    }

    /// 取り消しを頼む（止まるのを待たない。止まったら、結果が [`DisplayMeshPreparationOutcome::Cancelled`] になる。
    /// 作るスレッドは、頼んだ後に新しく三角形を作り始めない）
    pub fn request_cancel(&self) {
        self.work.stop();
        self.task.request_cancel();
    }

    /// 取り消しを頼んであるか
    pub fn is_cancel_requested(&self) -> bool {
        self.task.is_cancel_requested()
    }

    /// 終わっていれば、結果を受け取る（終わっていないとき・受け取った後は `None`）
    ///
    /// # Panics
    ///
    /// 三角形を作る処理の中で panic していた場合（その panic の文で panic する）。
    pub fn take_outcome(&mut self) -> Option<DisplayMeshPreparationOutcome> {
        Some(match self.task.take_outcome()? {
            TaskOutcome::Succeeded(()) => DisplayMeshPreparationOutcome::Prepared,
            TaskOutcome::Cancelled => DisplayMeshPreparationOutcome::Cancelled,
            TaskOutcome::Failed(never) => match never {},
            TaskOutcome::Panicked(message) => panic!("{message}"),
        })
    }
}

impl Drop for DisplayMeshPreparation {
    /// 手放すときも、作るスレッドに新しく三角形を作り始めさせない
    fn drop(&mut self) {
        self.work.stop();
    }
}

/// 表示用の三角形を作る仕事 `work` を、B-rep ごとに、別のスレッドに並べて行う（進み具合は、仕事から `progress`
/// で求めて `context` に知らせる）
///
/// 作るスレッドの数は、使えるスレッドの数から 1 つ引いた数（画面のスレッドの分を残す。1 つは作る）と、B-rep の数の
/// 小さいほうにする。このスレッドは、作るスレッドが終わるのを待ちながら、進み具合を知らせ、取り消しを確かめる
/// （1 つの B-rep に時間がかかっていても、取り消しをすぐに返せる）。取り消しで返ると、作るスレッドは、作りかけの
/// B-rep を作り終えてから止まる。
pub(crate) fn triangulate_display_meshes<P, E>(
    work: &Arc<DisplayMeshWork>,
    context: &TaskContext<P>,
    progress: impl Fn(&DisplayMeshWork) -> P,
) -> Result<(), TaskFailure<E>> {
    context.report_progress(progress(work));
    let threads = std::thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .saturating_sub(1)
        .max(1)
        .min(work.brep_count());
    let mut workers: Vec<BackgroundTask<(), Infallible, ()>> = (0..threads)
        .filter_map(|index| {
            let work = Arc::clone(work);
            BackgroundTask::spawn(&format!("display-mesh-{index}"), move |worker| {
                while !worker.is_cancel_requested() && work.triangulate_next() {}
                Ok(())
            })
            .inspect_err(|error| {
                tracing::warn!("cannot start a thread to build display meshes: {error}");
            })
            .ok()
        })
        .collect();
    if workers.is_empty() {
        // スレッドを 1 つも作れなければ、このスレッドで作る
        while !context.is_cancel_requested() && work.triangulate_next() {
            context.report_progress(progress(work));
        }
    }
    while !workers.is_empty() {
        if context.is_cancel_requested() {
            return Err(TaskFailure::Cancelled);
        }
        context.report_progress(progress(work));
        std::thread::sleep(WORKER_POLL_INTERVAL);
        let mut running = Vec::with_capacity(workers.len());
        for mut worker in workers {
            match worker.take_outcome() {
                None => running.push(worker),
                // 作るスレッドの panic は、この処理の panic にする
                Some(TaskOutcome::Panicked(message)) => panic!("{message}"),
                Some(_) => {}
            }
        }
        workers = running;
    }
    if context.is_cancel_requested() {
        return Err(TaskFailure::Cancelled);
    }
    context.report_progress(progress(work));
    Ok(())
}
