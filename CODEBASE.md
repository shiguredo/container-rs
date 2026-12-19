# container-rs

- testcontainers-rs を使っていた人が移行しやすいよう、次のトレイト定義を許可する:
  `Image` / `ImageExt` / `AsyncRunner` / `SyncRunner` / `LogConsumer` /
  `IntoContainerPort` / `CopyFileFromContainer`
- 上記の移行しやすさのため、クレート公開面 (`lib.rs` / `core` 等) の `pub use` re-export を許可する
