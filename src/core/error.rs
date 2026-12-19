//! エラー型。
//!
//! macOS (XPC) の内部エラーは `Error::Other` でラップする。

use std::error::Error as StdError;
use std::fmt;
use std::time::Duration;

use crate::core::ports::ContainerPort;

/// このクレートで使用する結果型。
pub type Result<T> = std::result::Result<T, Error>;

/// `EndOfStream` の表示に含めるログ末尾プレビューの上限バイト数。
const MAX_END_OF_STREAM_PREVIEW_BYTES: usize = 1024;

/// shiguredo_container で発生しうるエラー。
#[derive(Debug)]
pub enum Error {
    /// クライアントエラー。macOS では XPC のエラーもここに入る。
    Client(ClientError),
    /// コンテナが準備完了でない。
    WaitContainer(WaitContainerError),
    /// コンテナが指定ポートを公開していない。
    PortNotExposed {
        /// コンテナ ID。
        id: String,
        /// 公開されていないポート。
        port: ContainerPort,
    },
    /// exec 操作の失敗。
    Exec(ExecError),
    /// I/O エラー。
    Io(std::io::Error),
    /// その他のエラー。
    Other(Box<dyn StdError + Sync + Send>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Client(e) => write!(f, "client error: {e}"),
            Error::WaitContainer(e) => write!(f, "container is not ready: {e}"),
            Error::PortNotExposed { id, port } => {
                write!(f, "container '{id}' does not expose port {port}")
            }
            Error::Exec(e) => write!(f, "exec operation failed: {e}"),
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Other(e) => write!(f, "other error: {e}"),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Error::Client(e) => Some(e),
            Error::WaitContainer(e) => Some(e),
            Error::Exec(e) => Some(e),
            Error::Io(e) => Some(e),
            Error::Other(e) => Some(e.as_ref()),
            Error::PortNotExposed { .. } => None,
        }
    }
}

impl From<ClientError> for Error {
    fn from(e: ClientError) -> Self {
        Self::Client(e)
    }
}

impl From<WaitContainerError> for Error {
    fn from(e: WaitContainerError) -> Self {
        Self::WaitContainer(e)
    }
}

impl From<WaitLogError> for Error {
    fn from(e: WaitLogError) -> Self {
        Self::WaitContainer(WaitContainerError::WaitLog(e))
    }
}

impl From<ExecError> for Error {
    fn from(e: ExecError) -> Self {
        Self::Exec(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<tokio::task::JoinError> for Error {
    fn from(e: tokio::task::JoinError) -> Self {
        Self::Other(Box::new(e))
    }
}

/// クライアントエラー。macOS (XPC) では XPC の通信エラー・プロトコルエラーをここに入れる。
#[derive(Debug)]
pub enum ClientError {
    /// XPC の接続失敗。
    XpcConnect,
    /// XPC からエラー応答が返った。
    Xpc(String),
    /// XPC 呼び出しがタイムアウトした。
    XpcTimeout,
    /// イメージが見つからない。
    ImageNotFound(String),
    /// コンテナが見つからない。
    ContainerNotFound(String),
    /// コンテナ内のパスが見つからない (コンテナ自体は存在する)。
    ContainerPathNotFound(String),
    /// ネットワーク添付の設定が不正。
    NetworkConfiguration(crate::core::NetworkConfigurationError),
    /// コンテナをネットワークへ追加接続できなかった。
    ConnectNetwork(String),
    /// 設定エラー。
    Configuration(String),
    /// JSON パースエラー。
    Json(String),
    /// その他のクライアントエラー。
    Other(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::XpcConnect => write!(f, "XPC connect failed"),
            ClientError::Xpc(s) => write!(f, "XPC error: {s}"),
            ClientError::XpcTimeout => write!(f, "XPC request timed out"),
            ClientError::ImageNotFound(s) => write!(f, "image not found: {s}"),
            ClientError::ContainerNotFound(s) => write!(f, "container not found: {s}"),
            ClientError::ContainerPathNotFound(s) => write!(f, "container path not found: {s}"),
            ClientError::NetworkConfiguration(e) => write!(f, "network configuration error: {e}"),
            ClientError::ConnectNetwork(s) => {
                write!(f, "failed to connect container to network: {s}")
            }
            ClientError::Configuration(s) => write!(f, "configuration error: {s}"),
            ClientError::Json(s) => write!(f, "JSON parse error: {s}"),
            ClientError::Other(s) => write!(f, "{s}"),
        }
    }
}

impl StdError for ClientError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            ClientError::NetworkConfiguration(e) => Some(e),
            _ => None,
        }
    }
}

/// exec 操作のエラー。
#[derive(Debug)]
pub enum ExecError {
    /// exec プロセスの終了コードが期待値と異なる。
    ExitCodeMismatch {
        /// 期待していた終了コード。
        expected: i64,
        /// 実際の終了コード。
        actual: i64,
    },
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExecError::ExitCodeMismatch { expected, actual } => {
                write!(
                    f,
                    "exec process exited with code {actual}, expected {expected}"
                )
            }
        }
    }
}

impl StdError for ExecError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            ExecError::ExitCodeMismatch { .. } => None,
        }
    }
}

/// コンテナ準備完了待機のエラー。
#[derive(Debug)]
pub enum WaitContainerError {
    /// ログ待機に失敗した。
    WaitLog(WaitLogError),
    /// HTTP 待機に失敗した。
    #[cfg(feature = "http_wait_plain")]
    HttpWait(crate::core::wait::http_strategy::HttpWaitError),
    /// ヘルスチェックが設定されていない。
    HealthCheckNotConfigured(String),
    /// コンテナが unhealthy 状態である。
    Unhealthy(String),
    /// コンテナの起動がタイムアウトした。
    StartupTimeout {
        /// コンテナ ID。
        id: String,
        /// タイムアウト時間。
        timeout: Duration,
    },
    /// コンテナが予期しない終了コードで終了した。
    UnexpectedExitCode {
        /// 期待していた終了コード。
        expected: i64,
        /// 実際の終了コード。取得できない場合は `None`。
        actual: Option<i64>,
    },
}

impl fmt::Display for WaitContainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WaitContainerError::WaitLog(e) => write!(f, "failed to wait for container log: {e}"),
            #[cfg(feature = "http_wait_plain")]
            WaitContainerError::HttpWait(e) => write!(f, "{e}"),
            WaitContainerError::HealthCheckNotConfigured(s) => {
                write!(f, "healthcheck is not configured for container: {s}")
            }
            WaitContainerError::Unhealthy(s) => write!(f, "container is unhealthy: {s}"),
            WaitContainerError::StartupTimeout { id, timeout } => write!(
                f,
                "container startup timeout: container {id} did not become ready within {timeout:?}"
            ),
            WaitContainerError::UnexpectedExitCode {
                expected,
                actual: Some(actual),
            } => write!(
                f,
                "container exited with unexpected code: expected {expected}, actual {actual}"
            ),
            // actual: None は「期待コードと不一致」ではなく「終了コードを確認できなかった」
            // ことを示す (macOS の都度取得フォールバックで確認不能だった場合等)。
            WaitContainerError::UnexpectedExitCode {
                expected,
                actual: None,
            } => write!(
                f,
                "container exited, but its exit code could not be confirmed: expected {expected}"
            ),
        }
    }
}

impl StdError for WaitContainerError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            WaitContainerError::WaitLog(e) => Some(e),
            #[cfg(feature = "http_wait_plain")]
            WaitContainerError::HttpWait(e) => Some(e),
            WaitContainerError::HealthCheckNotConfigured(_) => None,
            WaitContainerError::Unhealthy(_) => None,
            WaitContainerError::StartupTimeout { .. } => None,
            WaitContainerError::UnexpectedExitCode { .. } => None,
        }
    }
}

impl From<WaitLogError> for WaitContainerError {
    fn from(e: WaitLogError) -> Self {
        Self::WaitLog(e)
    }
}

/// ログ待機のエラー。
#[derive(Debug)]
pub enum WaitLogError {
    /// ストリームがメッセージを見つける前に終端に達した。
    /// 診断のため、上限内で保持した直近ログを含める (空の可能性あり)。
    EndOfStream(Vec<u8>),
    /// I/O エラー。
    Io(std::io::Error),
}

impl fmt::Display for WaitLogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WaitLogError::EndOfStream(bytes) => {
                let total = bytes.len();
                // プレビューはログ末尾の上限バイト数のみ表示する。
                let tail = bytes.len().saturating_sub(MAX_END_OF_STREAM_PREVIEW_BYTES);
                let preview = String::from_utf8_lossy(&bytes[tail..]);
                write!(
                    f,
                    "end of stream reached before finding message (collected {total} bytes); log preview: {preview}",
                )
            }
            WaitLogError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl StdError for WaitLogError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            WaitLogError::Io(e) => Some(e),
            WaitLogError::EndOfStream(_) => None,
        }
    }
}

impl From<std::io::Error> for WaitLogError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl Error {
    /// 任意のエラーを `Other` で包む。
    pub fn other<E>(error: E) -> Self
    where
        E: Into<Box<dyn StdError + Send + Sync>>,
    {
        Self::Other(error.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_display_contains_variant_description() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "file missing");
        let err = Error::Io(io);
        assert!(
            err.to_string().contains("I/O error"),
            "Display がバリアントを表現すること"
        );
    }

    #[test]
    fn error_from_io_is_io_variant() {
        let io = std::io::Error::other("test");
        let err: Error = io.into();
        assert!(
            matches!(err, Error::Io(_)),
            "std::io::Error から Error::Io への変換が正しいこと"
        );
    }

    #[test]
    fn client_error_display_roundtrip() {
        let err = ClientError::ImageNotFound("nginx:latest".into());
        let text = err.to_string();
        assert!(
            text.contains("nginx:latest") && text.contains("image not found"),
            "ClientError::ImageNotFound の Display が画像参照を含むこと"
        );
    }

    #[test]
    fn wait_log_error_end_of_stream_display_contains_count_and_preview() {
        let bytes = b"hello world".to_vec();
        let err = WaitLogError::EndOfStream(bytes);
        let text = err.to_string();
        assert!(
            text.contains("11 bytes") && text.contains("log preview: hello world"),
            "EndOfStream の Display が合計バイト数とログプレビューを含むこと: {text}"
        );
    }

    #[test]
    fn wait_log_error_end_of_stream_display_limits_preview_to_tail() {
        let mut bytes = vec![b'a'; MAX_END_OF_STREAM_PREVIEW_BYTES];
        bytes.extend_from_slice(b"tail");
        let err = WaitLogError::EndOfStream(bytes);
        let text = err.to_string();
        assert!(
            text.contains("log preview: ") && text.ends_with("tail"),
            "EndOfStream の Display がログ末尾を含むこと: {text}"
        );
        assert!(
            !text.contains(&"a".repeat(MAX_END_OF_STREAM_PREVIEW_BYTES)),
            "EndOfStream の Display がプレビュー上限を超える先頭ログを含まないこと: {text}"
        );
    }

    #[test]
    fn wait_log_error_source_is_io_error() {
        let io = std::io::Error::other("io failed");
        let err = WaitLogError::Io(io);
        assert!(
            err.source().is_some(),
            "WaitLogError::Io は source を持つこと"
        );
    }

    #[test]
    fn wait_container_error_from_wait_log() {
        let wait = WaitLogError::EndOfStream(Vec::new());
        let err: WaitContainerError = wait.into();
        assert!(
            matches!(err, WaitContainerError::WaitLog(_)),
            "WaitLogError から WaitContainerError::WaitLog への変換が正しいこと"
        );
    }

    #[cfg(feature = "http_wait_plain")]
    #[test]
    fn http_wait_error_has_source_and_single_outer_prefix() {
        let err = Error::WaitContainer(WaitContainerError::HttpWait(
            crate::core::wait::HttpWaitError::NoResponseMatcher,
        ));
        let text = err.to_string();
        assert!(
            err.source().is_some(),
            "WaitContainerError::HttpWait は source を持つこと"
        );
        assert_eq!(
            text.matches("container is not ready:").count(),
            1,
            "HttpWait の Display は外側のプレフィックスだけを含むこと: {text}"
        );
    }

    #[test]
    fn startup_timeout_display_contains_id_and_timeout() {
        let err = WaitContainerError::StartupTimeout {
            id: "test-container".into(),
            timeout: Duration::from_secs(2),
        };
        let text = err.to_string();
        assert!(
            text.contains("test-container") && text.contains("2s"),
            "StartupTimeout の Display がコンテナ ID と timeout を含むこと: {text}"
        );
    }
}
