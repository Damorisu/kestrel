# kestrel-sys 명세 (M1: POSIX 부분)

- 근거: SEC-2·SEC-3·SEC-4·SEC-7
- 대상: macOS 14.2 이상, Apple Silicon(`aarch64-apple-darwin`). 다른 대상에서는 `compile_error!`로 멈춘다.
- 공통 규칙은 `docs/spec/m1.md` 1장이다.

## 1. crate 규칙

- lint: 작업 공간 lint를 물려받지 않고 `[lints]`를 직접 쓴다. 작업 공간 표에서 `unsafe_code`만 빼고, rust `unsafe_op_in_unsafe_fn = "deny"`, clippy `multiple_unsafe_ops_per_block = "deny"`를 더한다. 그 밖의 clippy deny 7종은 같다.
- FFI 선언
  - 모듈 단위 `unsafe extern "C"` 블록에 둔다. 정수만 받고 메모리를 건드리지 않는 함수(`geteuid`·`getpid`·`kill`·`killpg`·`flock`)는 `safe fn`으로 선언한다. 포인터를 받는 함수는 `unsafe` 블록 하나에 호출 하나다.
  - 가변 인자 함수(`fcntl`·`openat`)는 `...`로 선언하고 `openat`의 모드는 `c_uint`로 넘긴다(arm64에서 가변 인자는 스택으로 간다).
  - 구조체 출력은 C 정렬에 맞춘 바이트 버퍼(`#[repr(C, align(8))]`)로 받는다. 필드는 ABI 대조가 확인한 위치에서 안전한 코드로 읽는다. 호출자가 채워 넘기는 구조체(`pollfd`·`sigaction`)만 `#[repr(C)]` 형으로 정의한다.
- 반환 규약: `-1`과 errno를 쓰는 함수, 반환값이 곧 errno인 `posix_spawn*`, 성공(`0`)한 뒤 출력 길이를 추가로 확인하는 `sysctl`(실패는 `-1`과 errno)을 호출마다 구분한다. errno는 `__error()`로 호출 직후 읽는다.
- `EINTR`이면 같은 인자로 다시 부른다. 제한 시간이 있는 호출은 남은 시간으로 다시 부른다.
- 대장: `unsafe` 자리마다 `docs/security/unsafe.md`에 한 행을 쓴다. 불변식에는 그 자리에서 메모리 안전이 성립하는 근거를 쓴다: 포인터의 유효 범위·길이·수명·정렬, 다른 스레드와의 관계. `unsafe extern` 블록의 행에는 `safe fn`마다 메모리를 건드리지 않는 근거를 쓴다.
- 오류: `enum Error { Os { call: &'static str, errno: i32 }, Invalid(&'static str), Limit(&'static str), Unsupported(&'static str) }`. `Os`의 표시는 `<call>: errno <n>`이다.
- ABI 대조(SEC-2)
  - crate 안의 시험 모듈이 C 탐침을 `std::env::temp_dir()` 아래 새로 만든 폴더(이미 있으면 실패, 시험 끝에 지움)에 쓰고, `xcrun clang -arch arm64 -mmacosx-version-min=14.2 -Wall -Werror`로 만들어 실행한다.
  - 탐침이 출력한 값과 Rust 쪽 정의가 모두 같아야 한다: sys가 쓰는 구조체의 크기·정렬, 읽는 필드의 위치, 모든 상수.
  - `xcrun`이나 clang이 없으면 시험이 실패한다(건너뛰지 않음).
  - 기능마다 자기가 쓰는 항목을 더한다.

## 2. 기능

### ① 뼈대·ABI 대조·경로·난수·시간대

- 뼈대: crate, lint 표, ABI 대조 시험, 대장 첫 행.
- `random::fill(buf: &mut [u8]) -> Result<(), Error>`
  - `getentropy`를 256바이트씩 부른다. 빈 버퍼는 바로 성공한다.
- `time::local_offset(unix_seconds: i64) -> Result<i32, Error>`
  - `localtime_r`의 `tm_gmtoff`(초, 동쪽이 양수)를 돌려준다. `tm_zone`은 읽지 않는다.
  - `NULL`이면 `Os`, 절댓값이 86,400 이상이면 `Invalid`다.
- `time::monotonic_raw() -> Duration`
  - `clock_gettime(CLOCK_MONOTONIC_RAW)`. 잠자기 동안에도 늘어난다.
  - `std::time::Instant`는 잠자기 동안 멈추므로 제한 시간에는 이것을 쓴다.
  - 올바른 시계 ID로는 실패하지 않는다. `EINTR` 밖의 실패에서는 프로세스를 끝낸다(`abort`).
- `fs::Dir`: 신뢰한 루트 폴더 핸들(SEC-4). `OwnedFd`를 갖고 Drop에서 닫는다. `AsFd`와 `try_clone`을 구현한다.
  - `Dir::open(path: &Path)`: 절대 경로만 받는다. `O_RDONLY|O_DIRECTORY|O_CLOEXEC`로 연다. 루트까지의 링크는 따른다(사용자가 고른 신뢰 경로).
  - 상대 경로 `rel: &Path`의 규칙. 하나라도 어기면 `Invalid`다.
    - 비어 있지 않고 `/`로 시작하거나 끝나지 않는다.
    - 성분마다 비어 있지 않고 `.`·`..`가 아니며 NUL이 없다. 이름의 길이는 파일 시스템이 판정한다(APFS는 UTF-16 255단위라 한글 이름은 765바이트까지 있다).
    - 전체 1,023바이트 이하, 성분 64개 이하다.
  - 해석
    - 여러 성분은 `openat(…, O_NOFOLLOW_ANY)`로 한 번에 열어 중간 링크까지 거부한다.
    - 이름을 만들거나 지우거나 바꾸거나 조회하는 호출은 부모를 이렇게 연 뒤 마지막 성분 하나로 부른다.
    - 마지막 성분이 링크일 때: `open_dir`·`open_file`·`create_file`·`open_or_create`·`create_dir`·`remove_dir`은 실패하고, `remove_file`·`rename`·`rename_new`·`metadata`는 링크를 따라가지 않고 링크 자신을 다룬다.
  - `open_dir(&self, rel) -> Result<Dir>`: `O_RDONLY|O_DIRECTORY|O_NOFOLLOW_ANY|O_CLOEXEC`.
  - `open_file(&self, rel) -> Result<File>`
    - `O_RDONLY|O_NOFOLLOW_ANY|O_CLOEXEC|O_NONBLOCK`로 연다.
    - 연 fd를 `fstat`해 일반 파일이 아니면 `Invalid`다.
  - `open_writable(&self, rel) -> Result<File>`: `open_file`과 같고 `O_RDWR`로 연다(만들지 않는다).
  - `create_file(&self, rel) -> Result<File>`: `O_WRONLY|O_CREAT|O_EXCL|O_NOFOLLOW_ANY|O_CLOEXEC`, 권한 0600.
  - `open_or_create(&self, rel) -> Result<File>`
    - `O_RDWR|O_CREAT|O_NOFOLLOW_ANY|O_CLOEXEC|O_NONBLOCK`, 권한 0600.
    - 일반 파일이 아니면 `Invalid`다.
  - `create_dir(&self, rel)`: `mkdirat`, 권한 0700.
  - `remove_file(&self, rel)`·`remove_dir(&self, rel)`: `unlinkat`(폴더는 `AT_REMOVEDIR`).
  - `rename(&self, from, to_dir: &Dir, to)`: `renameat`. 대상이 있으면 원자적으로 바꾼다.
  - `rename_new(&self, from, to_dir: &Dir, to)`
    - `renameatx_np(RENAME_EXCL)`. 대상이 있으면 `Os`(`EEXIST`)다.
    - `ENOTSUP`이면 `Unsupported`다. 다른 방법으로 대신하지 않는다.
  - `metadata(&self, rel) -> Result<Metadata>`: `fstatat(AT_SYMLINK_NOFOLLOW)`.
    - `Metadata { kind, len: u64, mode: u16, uid: u32, dev: i32, ino: u64, modified: (i64, u32) }`
    - `mode`는 권한 비트(`0o7777`)이고, `modified`는 (초, 나노초)다.
    - `kind`는 `File`·`Dir`·`Symlink`·`Other`다.
  - `entries(&self) -> Result<Vec<Entry>>`
    - `openat(self, ".", O_RDONLY|O_DIRECTORY|O_CLOEXEC)`로 새로 연 fd(읽기 위치를 따로 갖는다)에 `getattrlistbulk`를 0이 나올 때까지 부른다.
    - `.`·`..`를 빼고 `Entry { name: OsString, kind }`를 이름 바이트순으로 돌려준다. 종류를 알 수 없는 항목은 `Other`다.
    - 묶음 안의 기록은 길이(4바이트), 돌려준 속성(20), 오류(4, 있을 때만), 이름의 위치와 길이(8), 종류(4) 순서이고, 읽을 때마다 기록의 길이 안인지 확인한다. 어긋나면 `Invalid`다.
    - APFS는 풀어쓰면 255단위를 넘는 이름(완성형 한글 85자부터)에서 묶음이 끝나면 남은 항목이 있어도 0을 돌려준다. `readdir`도 같다. 그래서 자리가 모자라 끝난 묶음 바로 뒤의 0은 믿지 않고, 버퍼를 32 KiB에서 8배씩(128 MiB까지) 키워 처음부터 다시 읽는다.
    - 같은 폴더에서 이름의 22비트 해시가 겹치는 둘 가운데 하나가 255단위를 넘으면 그 자리에서 목록이 끝난다. 어느 API로도 피할 수 없어 한계로 남긴다. 항목이 1,000개인 폴더에서 긴 이름 하나당 약 0.02%다.
    - 항목이 100,000개를 넘으면 `Limit`다.
  - `sync(&self)`: `fsync`.
- `fs::copy_metadata(from: &File, to: &File) -> Result<()>`: `fcopyfile(…, NULL, COPYFILE_METADATA)`로 권한·ACL·확장 속성·시각을 옮긴다.
- 완료 조건
  1. ABI 대조가 ①이 쓰는 구조체(`stat`·`tm`·`timespec`·`attrlist`)와 상수를 모두 확인한다.
  2. 경로 규칙: 빈 문자열, `/a`, `a/`, `a//b`, `.`, `..`, `a/../b`, NUL, 1,024바이트 경로, 65 성분이 모두 `Invalid`다. 한글 255자 이름은 만들고 열고 목록에서 볼 수 있다.
  3. 상대 경로의 링크: 중간 성분이 링크면 모든 호출이 실패한다. 마지막 성분이 링크면 위 해석 규칙대로 실패하거나 링크 자신만 다룬다. 어느 경우에도 링크가 가리키는 루트 밖은 읽히거나 바뀌지 않는다.
  3a. `entries`를 같은 `Dir`에서 두 번, 두 스레드에서 함께 불러도 같은 목록이다. 긴 한글 이름 100개를 섞은 700개가 하나도 빠지지 않는다.
  4. 경로 교체 경쟁: 다른 스레드가 루트 안 폴더를 루트 밖을 가리키는 링크와 계속 맞바꾸는 동안 `open_file`·`create_file`을 수천 번 불러도 루트 밖 파일을 읽거나 만들지 않는다.
  5. umask 022에서 만든 파일은 0600, 폴더는 0700이다.
  6. `rename_new`는 대상이 있으면 `EEXIST`이고, `rename`은 대상을 바꾼다.
  7. `random::fill`: 0·1·256·257·10,000바이트가 성공하고, 10,000바이트를 두 번 받으면 서로 다르다.
  8. `local_offset`: 시험이 자기 시험 실행 파일을 `TZ` 환경으로 다시 띄워 확인한다. `Asia/Seoul` 32,400, `America/New_York`의 1월 −18,000·7월 −14,400이다.
  9. `monotonic_raw`를 이어 읽으면 줄지 않는다.

### ⑪ 프로세스 실행 (SEC-3)

- `process::Spawn`
  - `Spawn::new(program: &Path) -> Result<Spawn>`: 절대 경로만 받고 NUL이 없어야 한다. `posix_spawnp`(PATH 탐색)는 쓰지 않는다.
  - `arg(&OsStr)`·`args(…)`: NUL이 없는 인자만 더한다. NUL이 있으면 `Invalid`다. `argv[0]`은 `program` 경로다.
  - `env(key: &OsStr, value: &OsStr)`
    - 환경은 비어 있고 더한 변수만 넘긴다.
    - 키는 비어 있지 않고 `=`·NUL이 없어야 하며, 값에는 NUL이 없어야 한다. 같은 키를 두 번 주면 `Invalid`다.
  - `cwd(&Path)`: NUL이 없는 절대 경로만 받는다. `posix_spawn_file_actions_addchdir_np`로 바꾼다.
  - `stdin`·`stdout`·`stderr(Io)`: `Io::Null`(기본), `Io::Pipe`, `Io::Inherit`, `Io::Fd(OwnedFd)`.
  - `keep_fd(fd: OwnedFd, target: i32)`: 3 ≤ `target` ≤ 63. 대상 번호가 겹치면 `Invalid`다.
  - `new_session()`: 자식을 새 세션의 주인으로 띄운다. 제어 단말이 없고, 부모의 단말이 닫혀도 남는다. `SETPGROUP` 대신 `POSIX_SPAWN_SETSID`를 쓴다.
  - 한도: 인자 4,096개, 환경 변수 256개, 인자와 환경의 바이트 합 512 KiB. 넘으면 `Limit`다.
- `spawn(self) -> Result<Child>`
  - 속성: `POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETPGROUP`(그룹 0, 곧 자식 PID) `| POSIX_SPAWN_SETSIGMASK`(빈 마스크) `| POSIX_SPAWN_SETSIGDEF`(1~31 중 `SIGKILL`·`SIGSTOP`을 뺀 모두).
  - 파일 동작
    - `Null`: `/dev/null`을 `addopen`한다(0은 `O_RDONLY`, 1·2는 `O_WRONLY`).
    - `Pipe`: `std::io::pipe`로 만든 자식 쪽 끝을 `adddup2`한다.
    - `Inherit`: 같은 번호를 `addinherit_np`한다.
    - `Fd`·`keep_fd`: `adddup2`한다. 원래 번호가 자기 대상 번호와 같으면 `addinherit_np`한다.
    - 파일 동작은 차례대로 돌므로, 원래 번호가 다른 항목의 대상 번호(0·1·2·`keep_fd` 대상)와 겹치면 부모에서 먼저 `fcntl(F_DUPFD_CLOEXEC, 64)`로 64 이상 번호에 복제해 그 번호를 쓴다.
  - spawn이 끝나면 부모는 자식에게 준 fd(파이프의 자식 쪽 끝, `Io::Fd`, `keep_fd`, 위 복제본)를 닫는다.
  - 속성·파일 동작 객체는 성공과 실패 모두에서 `destroy`한다. `posix_spawn`이 돌려준 값이 0이 아니면 `Os { call: "posix_spawn", errno: 값 }`이다.
- `Child`
  - `pid()`, `stdin`·`stdout`·`stderr`(`Option<PipeWriter>`·`Option<PipeReader>`, 꺼내 쓸 수 있다)
  - `try_wait() -> Result<Option<ExitStatus>>`(`WNOHANG`), `wait() -> Result<ExitStatus>`
  - `ExitStatus`는 `Exited(i32)`·`Signaled(i32)`다.
  - `signal(Signal)`: `kill`. 거둔 뒤에는 `Invalid`다(PID 재사용 방지).
  - `signal_group(Signal)`: `killpg(pid)`. 자식이 만든 프로세스 그룹 전체에 보낸다.
    - 거둔 뒤에는 `Invalid`다. 그룹이 비면 그 ID가 다른 프로세스에 다시 쓰일 수 있다.
  - `has_ended() -> Result<bool>`: 자식이 끝났는지를 거두지 않고 본다(`waitid`의 `WNOHANG | WEXITED | WNOWAIT`). 거두기 전에는 PID와 그룹 번호가 다시 쓰이지 않으므로, 그동안 `signal_group`으로 남은 것을 끝낼 수 있다. 거둔 뒤에는 참이다.
  - `has_company() -> bool`: 자식의 그룹에 아직 도는 프로세스가 있는지 본다(`killpg(pid, 0)`). 끝나서 거두기를 기다리는 자식만 남았거나 이미 거뒀으면 거짓이다.
  - Drop은 신호도 거두기도 하지 않는다. 거두기는 호출자 몫이다(`wait`·⑫의 `wait_timeout`).
- `Signal`: `Hup`·`Int`·`Quit`·`Kill`·`Term`·`Chld`·`Usr1`·`Usr2`. 번호는 ABI 대조로 확인한다.
- `terminate(pid: i32) -> Result<()>`: 자식이 아닌 프로세스 하나에 `SIGTERM`을 보낸다. pid가 1 이하면 `Invalid`다. 받을 프로세스가 맞는지는 부르는 쪽이 ⑬으로 먼저 확인한다.
- 완료 조건
  1. ABI 대조가 spawn 플래그, 신호 번호, `waitpid`·`waitid` 옵션 값, `siginfo_t`의 크기·정렬과 `si_pid`의 위치를 확인한다. 종료 상태 해석은 단위 시험으로 확인한다.
  2. `/usr/bin/env`를 변수 없이 띄우면 출력이 비고, `env("A", "1")`이면 `A=1`과 줄바꿈뿐이다.
  3. 부모가 `FD_CLOEXEC`이 없는 fd를 열어 두어도 자식에 열린 fd는 0·1·2와 `keep_fd` 대상뿐이다.
  4. 자식의 프로세스 그룹 ID가 자식 PID와 같다.
  5. 부모가 `SIGPIPE`를 무시해도 자식은 기본 동작을 받는다: 읽는 쪽을 닫은 파이프에 계속 쓰는 자식이 `Signaled(13)`로 끝난다.
  6. 상대 경로·NUL·환경 키 위반·한도 초과는 자식을 띄우지 않고 `Invalid`나 `Limit`다. 없는 실행 파일은 `Os`(`ENOENT`)다.
  7. `signal_group(Term)`이 자식과 그 자식(같은 그룹)을 모두 끝낸다.
  8. 거둔 뒤 `signal`·`signal_group`은 `Invalid`다.
  9. 원래 번호와 대상 번호가 엇갈린 `keep_fd` 둘(3→4, 4→3)이 자식에서 서로 바뀐 채 보인다.
  10. 자식이 먼저 끝나고 그 자식(같은 그룹)이 SIGTERM을 듣지 않고 남아도 `has_ended`와 `has_company`가 참이고, SIGKILL 뒤에는 `has_company`가 거짓이 된다. 그 뒤에 거둔 종료 상태는 자식의 것이다.

### ⑫ poll·시그널 자기 파이프·제한 시간 대기

- `poll::poll(items: &mut [PollItem], timeout: Option<Duration>) -> Result<usize>`
  - `PollItem::new(fd: BorrowedFd, read: bool, write: bool)`. 결과는 `readable()`·`writable()`·`hangup()`·`error()`로 읽는다.
  - `POLLNVAL`이 나오면 `Invalid`다. 항목은 4,096개까지, 제한 시간은 `i32::MAX` 밀리초까지다(밀리초로 올림).
  - `EINTR`이면 `monotonic_raw`로 잰 남은 시간으로 다시 부른다.
- `signal::SignalPipe::install(signals: &[Signal]) -> Result<&'static SignalPipe>`
  - 프로세스에 한 번만 설치한다. 두 번째 호출은 `Invalid`다.
  - 처리기를 거는 도중 `sigaction`이 실패하면 그 오류를 돌려준다. 파이프와 이미 건 처리기는 남고 다시 설치할 수 없으므로, 호출자는 이 실패를 시작 단계의 치명적 오류로 다룬다.
  - 받을 수 있는 신호는 `Chld`·`Int`·`Quit`·`Term`·`Hup`·`Usr1`·`Usr2`이고, 나머지는 `Invalid`다.
  - 파이프 두 끝은 `O_NONBLOCK`·`FD_CLOEXEC`이다. 쓰기 끝은 전역 `AtomicI32`에 두고 닫지 않는다.
  - 받은 신호는 전역 `AtomicU32` 비트 집합(신호마다 한 비트)에 표시하고, 파이프는 깨우기에만 쓴다. 쓰기 끝과 비트 집합은 처리기를 걸기 전에 준비한다.
  - 처리기
    - errno를 저장했다가 되돌린다.
    - 비트를 `fetch_or`로 켜고 깨우기 바이트 하나를 쓰기 끝에 `write`한다. 파이프가 가득 차면 버린다(깨우기는 합쳐져도 된다).
    - 처리기 안에서는 원자 연산과 `write`·`__error`만 쓴다(비동기 신호 안전).
  - `sigaction` 플래그는 `SA_RESTART`이고, `SIGCHLD`에는 `SA_NOCLDSTOP`을 더한다.
  - `fd() -> BorrowedFd<'static>`: poll에 넣는 읽기 끝.
  - `clear_wake(&self) -> Result<()>`: 깨우기 바이트를 `EAGAIN`까지 읽어 버린다.
  - `pending(&self) -> Vec<Signal>`(지우지 않음), `take(&self, Signal) -> bool`(그 비트를 지우고 켜져 있었는지), `take_all(&self) -> Vec<Signal>`
  - 쓰는 차례: poll로 깨면 `clear_wake` 뒤 `take`·`take_all`로 가져간다. 같은 신호가 여러 번 와도 하나로 합쳐진다.
  - 읽기 끝을 기다리는 쪽은 한 번에 하나다(단일 소비자). `wait_timeout`도 그 소비자가 부른다. 여러 스레드가 함께 기다리면 한쪽이 깨우기를 먼저 읽어 다른 쪽이 제한 시간까지 기다릴 수 있다.
- `Child::wait_timeout(&mut self, pipe: &SignalPipe, timeout: Duration) -> Result<Option<ExitStatus>>`
  - `try_wait` → `poll(pipe.fd(), 남은 시간)` → `clear_wake`를 끝날 때까지 되풀이한다.
  - 신호 비트는 지우지 않는다(`Chld` 포함). 돌아갈 때 켜진 비트가 있으면 깨우기 바이트를 하나 다시 써서, 파이프를 기다리는 다른 쪽이 신호를 놓치지 않게 한다.
  - `SIGCHLD`는 어느 자식이 끝났는지 알려 주지 않는다. 자식이 여럿이면 `Chld`를 가져간 쪽이 모든 자식에 `try_wait`을 부른다.
  - 시간이 다 되면 `None`이다. `Chld`를 설치하지 않은 파이프면 `Invalid`다.
- 완료 조건
  1. ABI 대조가 `pollfd`·`sigaction`의 크기와 필드 위치, `POLL*`·`SA_*`·`O_NONBLOCK`·`F_SETFL` 값을 확인한다.
  2. 빈 파이프를 50ms 제한으로 poll하면 0을 돌려주고, 걸린 시간은 45ms 이상 500ms 미만이다. 쓴 파이프는 읽기 가능이고, 쓰기 끝을 닫으면 `hangup`이다.
  3. 설치 시험은 따로 된 통합 시험 파일(별도 프로세스)에서 한다.
     - 자기 자신에게 `Usr1`을 보내면 fd가 읽기 가능해지고 `take(Usr1)`이 참이다.
     - `wait_timeout`을 거친 뒤에도 그 전에 온 `Usr1`의 비트와 깨우기가 남는다.
     - 두 번째 설치와 `Kill` 설치는 `Invalid`다.
  4. `/bin/sleep 5`를 100ms 제한으로 기다리면 `None`이다. 이어서 `signal(Kill)` 뒤 1초 제한으로 기다리면 `Some(Signaled(9))`다.

### ⑬ 상대 신원·잠금·프로세스 계보 (SEC-7)

- `peer::identity(sock: BorrowedFd) -> Result<Peer>`
  - `Peer { uid: u32, gid: u32, pid: i32, pid_version: i32 }`
  - `getpeereid`로 uid·gid를 얻는다.
  - `getsockopt(SOL_LOCAL, LOCAL_PEERPID)`로 pid를 얻는다. 길이는 4여야 한다.
  - `getsockopt(SOL_LOCAL, LOCAL_PEERTOKEN)`으로 감사 토큰을 얻는다. 길이는 32여야 한다.
  - 토큰은 libbsm(`#[link(name = "bsm")]`)의 `audit_token_to_pid`·`audit_token_to_pidversion`·`audit_token_to_euid`로만 푼다.
  - 토큰의 pid가 `LOCAL_PEERPID`와 같고, 토큰의 euid가 `getpeereid`의 uid와 같아야 한다. 다르거나 길이가 틀리면 `Invalid`다.
  - 신원은 접속한 순간의 상대 프로세스다(fd를 넘겨받은 프로세스가 아니다).
  - `Peer::code(&self) -> Result<Code>`: 위에서 확인한 감사 토큰을 `SecCodeCopyGuestWithAttributes`(`kSecGuestAttributeAudit`)에 주어 살아 있는 프로세스의 코드 서명을 얻는다. `peer::own_code()`는 `SecCodeCopySelf`로 자기 것을 얻는다.
    - `Code { hash: [u8; 20], hardened: bool }`. `SecCodeCheckValidity`가 성공한 뒤 `SecCodeCopySigningInformation`(`kSecCSDynamicInformation`)의 `kSecCodeInfoUnique`에서 해시를, `kSecCodeInfoStatus`에서 상태를 읽는다. 해시가 20바이트가 아니면 `Invalid`다.
    - `hardened`는 유효(0x1)와 runtime(0x10000)이 켜지고 디버거 연결(0x1000_0000)과 디버거 허용(0x4)이 꺼진 것이다.
    - 디스크의 실행 파일을 다시 읽어 비교하지 않는다.
  - `Peer::is_same_user(&self) -> bool`: 상대의 uid가 `geteuid()`와 같은지다.
- `fs::ensure_private_dir(parent: &Dir, rel: &Path) -> Result<Dir>`: 소켓 폴더 확인
  - `mkdirat` 0700으로 만들고, 이미 있으면(`EEXIST`) 그대로 쓴다.
  - `open_dir`로 연다. 연 fd를 `fstat`해 폴더이고 소유자가 `geteuid()`이며 `mode & 0o077 == 0`이어야 한다. 아니면 `Invalid`다.
- `lock::LockFile`
  - `try_exclusive(dir: &Dir, rel) -> Result<Option<LockFile>>`, `try_shared(…)`, `exclusive(…)`(막힘, `EINTR` 재시도)
  - `open_or_create`로 연 뒤 `flock`한다. 막혀 있으면(`EWOULDBLOCK`) `Ok(None)`이다.
  - Drop에서 닫아 푼다.
- `lineage::proc_info(pid: i32) -> Result<Option<ProcInfo>>`
  - `sysctl {CTL_KERN, KERN_PROC, KERN_PROC_PID, pid}`로 `kinfo_proc` 버퍼(정렬 맞춤)를 채운다.
  - `sysctl`이 실패하면 `Os`다. 성공한 뒤 돌려받은 길이가 0이면 `None`(없는 프로세스)이고, 구조체 크기와 다르면 `Invalid`다.
  - `ProcInfo { pid: i32, ppid: i32, uid: u32, start: (i64, i32), terminal: bool }`. `start`는 (초, 마이크로초), `uid`는 유효 사용자, `terminal`은 제어 단말이 있는지다.
- `lineage::program(pid: i32) -> Result<PathBuf>`: `proc_pidpath`로 실행 파일의 절대 경로를 얻는다. 4,096바이트까지다.
- `lineage::arguments(pid: i32, count: usize) -> Result<Vec<OsString>>`: `sysctl {CTL_KERN, KERN_PROCARGS2, pid}`의 버퍼에서 인자를 앞에서 `count`개까지 얻는다. 환경 변수는 돌려주지 않는다. 버퍼는 1 MiB까지고 형식이 다르면 `Invalid`다.
- `lineage::ancestors(pid: i32, max_depth: usize) -> Result<Lineage>`
  - `ancestors_with(pid, max_depth, query)`가 조회 함수를 받아 같은 판정을 한다(합성 계보 시험용). `ancestors`는 `proc_info`를 넘긴다.
  - `Lineage { chain: Vec<ProcInfo>, end: End }`, `End::Root`(pid 1 도달) 또는 `End::Broken(Reason)`
  - 한 단계: 자식 C 조회 → 부모 P(`C.ppid`) 조회 → C 재조회.
    - 재조회한 C의 ppid·시작 시각이 처음과 다르면 `Changed`다.
    - `P.start`가 `C.start`보다 늦으면 `StartOrder`다(PID 재사용).
  - 그 밖의 끊김: 없는 프로세스는 `NotFound`, 조회 오류는 `QueryFailed`, 이미 본 pid는 `Cycle`, `max_depth` 초과는 `TooDeep`이다.
  - `max_depth`는 1~256이고, 밖이면 조회하지 않고 `Invalid`다. 조회가 끊긴 것은 오류가 아니라 `Broken`으로 돌려준다.
- 완료 조건
  1. ABI 대조가 `audit_token_t`(32바이트)와 `kinfo_proc`의 크기, `p_starttime`·`p_pid`·`e_ppid`·`e_ucred.cr_uid`·`e_tdev` 위치, `SOL_LOCAL`·`LOCAL_PEERPID`·`LOCAL_PEERTOKEN`·`LOCK_*`·`CTL_KERN`·`KERN_PROC`·`KERN_PROC_PID` 값을 확인한다.
  2. `std::os::unix::net` 소켓 쌍에서 `identity`가 자기 uid를 돌려준다. ⑪로 띄운 다른 프로세스가 접속하면 그 프로세스의 pid를 돌려준다.
  3. `ensure_private_dir`: 권한 0755인 기존 폴더는 `Invalid`이고, 링크와 일반 파일은 `open_dir`에서 `Os`(`ELOOP`·`ENOTDIR`)로 실패한다. 어느 경우에도 `Dir`을 돌려주지 않는다.
  4. `LockFile`
     - 같은 파일에 `try_exclusive`를 두 번 하면 두 번째는 `None`이고, 첫 잠금을 놓으면 다시 성공한다.
     - ⑪로 띄운 자식에는 잠금 fd가 새지 않는다.
  5. 계보
     - 자기 pid의 `ancestors`는 `Root`로 끝나고 첫 원소가 자기 pid다.
     - 없는 pid는 `Broken(NotFound)`다.
     - `max_depth` 0과 257은 `Invalid`다.
     - `Changed`·`StartOrder`·`Cycle`·`TooDeep`·`QueryFailed`는 `ancestors_with`의 합성 계보 시험으로 확인한다.
  6. 자기와 접속한 시험 프로세스의 `code`가 `own_code`와 같고, 다른 프로그램은 다르다. 같은 파일을 hardened runtime으로 서명해 띄우면 `hardened`가 참이다.
  7. ⑪로 띄운 프로세스의 `program`과 `arguments`가 띄울 때 준 것과 같다. `new_session`으로 띄운 자식의 그룹 번호는 자기 pid이고 제어 단말이 없다. 인자 버퍼의 끊김·넘침·빈 인자는 합성 바이트로 확인한다.

### 메모리

- `memory::pressure() -> Result<Pressure>`: macOS가 알리는 메모리 압박이다. `kern.memorystatus_vm_pressure_level`이 1이면 `Normal`, 2~3이면 `Warning`, 4 이상이면 `Critical`이다.

### ⑭ 터미널

- `terminal::take_terminal(BorrowedFd<'_>) -> Result<()>`은 호출 스레드에서 SIGTTOU를 막고 `tcsetpgrp`로 자기 프로세스 그룹을 단말의 앞에 둔다. 실패해도 이전 신호 마스크를 복원해 본다.

## 3. Apple 프레임워크 (M2)

`apple` 모듈의 안전한 API다. 이 장의 번호는 M2다. 1장의 lint·대장·C 탐침 규칙을 잇는다. `Result<T>`는 기존 Error를 쓰고 프레임워크 호출 실패에 `Framework(&'static str)`을 더한다. 잘못된 값·스레드·상태는 Invalid, 크기·개수 초과는 Limit이다. 선택적인 부재만 None이다.

### ① 메시지 ABI·객체 수명

- `pool<R>(f: impl for<'p> FnOnce(&'p Pool) -> R) -> R`은 같은 스레드에서 자동 해제 풀을 쌓고 역순으로 푼다. 풀 표지는 전송·공유하지 않는다.
- `Owned<T>::borrow(&self) -> Borrowed<'_, T>`, `Borrowed<'a, T>::retain(&self) -> Owned<T>`. 생성자와 형 표지는 sys가 통제한다. alloc·new·copy·mutableCopy 계열은 +1, init은 기존 소유권을 소비하고 실제 반환 객체만 받는다. +0은 소유자 또는 풀 중 유효한 수명 안에서만 빌린다. 보관할 때 retain, 소유권 하나마다 Drop에서 release 한 번이다.
- 원시 핸들·임의 셀렉터·함수 포인터 변환은 비공개다. 수신자는 NonNull이다. nil이면 간접 구조체 반환 버퍼가 초기화되지 않을 수 있어 호출 전에 거부한다. nil 금지 인자, 색 공간, 범위를 먼저 검사한다. 메시지와 super 메시지는 각각 한 번만 `extern "C-unwind"`로 선언하고 고정 인자·반환 형별로 같은 ABI의 함수 포인터로 바꾼다. 가변 인자와 stret는 쓰지 않는다.
- 값으로 오가는 Point·Size·Rect·Range16(location, length)·CFRange·변환 행렬은 C 배치다. BOOL은 bool, CF Boolean은 u8, CGFloat는 f64, NSInteger·CFIndex는 isize, NSUInteger는 usize다.
- 기능마다 사용 항목을 C 탐침(AppKit은 Objective-C 모드)으로 대조한다. 크기·정렬·전체 필드 위치·상수·외부 심볼과 메서드 형 부호화를 확인한다. unsafe 블록당 호출 하나, 변환과 호출은 별도 대장 행이다.
- NSValue의 Range16 포장은 location과 length의 합이 usize를 넘으면 호출 전에 Invalid를 돌려준다.
- 완료 조건은 NSValue의 Rect·Range16 왕복, nil 수신 시 호출 0회, 중첩 풀 밖에 유지한 객체의 최종 해제 1회, 빌린 값의 풀 밖 반출 컴파일 실패다.

### ② 메인 큐·클래스·콜백

- `Main::get() -> Result<Main>`은 pthread_main_np가 1일 때만 성공한다. 필드는 비공개이고 Main과 모든 AppKit 핸들은 Send·Sync가 아니다. 아래 AppKit 함수는 &Main을 받고 풀 안에서만 실행한다. 해제도 메인에서 풀 안에 둔다.
- `dispatch(f: impl FnOnce(&Main) + Send + 'static) -> Result<()>`은 대기 1,024개까지다. dispatch_async_f에 _dispatch_main_q의 주소를 주고 콜백이 소유 상태를 한 번 회수한다. 동기 대기하지 않는다.
- `later(&Main, Duration, impl FnOnce(&Main) + 'static) -> Result<()>`은 `dispatch_time(0, 나노초)`와 `dispatch_after_f`로 메인 큐에 한 번 예약한다. 메인 스레드 전용이라 `Send`가 필요 없으며 1시간 초과는 `Invalid("delay")`, 대기 1,024개 한도는 `dispatch`와 공유한다.
- 큐 콜백이 작업 소유권을 회수하면 대기 수에서 빼므로 실행 중에도 빈 자리에 새 작업을 예약할 수 있다.
- 클래스 등록은 고정된 이름마다 OnceLock으로 직렬화한다. 할당 뒤 ivar(포인터 정렬 지수 3)·메서드·프로토콜 성공을 확인하고 등록한다. 실패한 미등록 쌍은 폐기한다. dealloc은 슬롯을 먼저 비우고 상태를 한 번 해제한 뒤 super에 넘긴다.
- 모든 IMP와 큐 콜백은 `extern "C"`다. 본문 전체를 catch_unwind로 감싸고 패닉이면 고정 사건명만 기록하고 abort한다. 기본 패닉 출력에도 입력값을 남기지 않는다. 외래 예외를 복구하지 않고 경계에서 종료한다. 재진입 가능한 호출 전에는 가변 대여와 잠금을 푼다.
- 완료 조건은 작업자의 Main 획득 거부, 전송·공유 컴파일 실패, 메인 큐에서 한 번 실행, 대기 한도, 중복 등록 1회, 상태 Drop 1회다. 별도 자식에서 패닉과 Objective-C 예외 모두 다음 동작 없이 비정상 종료하고 패닉 기록에 합성 본문이 없어야 한다.

### ③ CF 소유권·문자열

- `CfString::new(s: &str) -> Result<Self>`, `to_utf8(&self, max: usize) -> Result<String>`. 최대 4 MiB다. Create·Copy는 비널 확인 후 소유하고 Drop에서 CFRelease한다. Get은 빌리고 연장할 때만 CFRetain한다. CG 전용 해제 함수가 있는 형은 해당 함수로 한 번 놓는다.
- CFStringCreateWithBytes로 복사한다. 역변환은 UTF-16 길이부터 제한하고 CFStringGetBytes로 필요량을 잰 뒤 복사한다. 두 번 모두 전체 단위를 변환하고 실제 바이트 수도 일치해야 한다. NSString 연결은 소유권을 늘리지 않는다.
- `to_utf8`의 `max`가 4 MiB를 넘으면 조회 전에 Limit을, 짝 없는 대리는 Invalid를, 길이·변환·바이트 수 불일치는 Framework를 돌려준다.
- 완료 조건은 빈 글·중간 NUL·한글·비BMP 왕복, 짝 없는 대리 거부, 정확히 4 MiB 성공과 1바이트 초과 시 복사 전 거부, NULL 해제 0회다.

### ④ 비트맵·그리기 기본형

- `Bitmap::picture(w: u32, h: u32, scale: u8) -> Result<Self>`는 각 변 1pt 이상, 배율 1·2, 배율을 곱한 각 변 10,000px 이하, 화소 합 40,000,000 이하를 할당 전에 확인한다.
- `Bitmap::new(w: u32, h: u32, scale: u8) -> Result<Self>`, `canvas(&mut self) -> Canvas<'_>`. 변 200~4096pt, 배율 1·2, 곱한 화소 합 40,000,000 이하를 할당 전에 확인한다. sRGB, BGRA8 선곱 알파 0x2002, 자동 버퍼·행 길이로 만든다. 실제 stride와 높이의 곱을 검사한다.
- `Canvas::polygon(&[Point], Rgba) -> Result<()>`은 유한한 점 3~16개를 확인하고 Core Graphics 경로를 닫아 채운다. 점 수가 범위를 벗어나면 Limit, 비유한 좌표면 Invalid다.
- Canvas의 가변 메서드 `fill(Rect, f64, Rgba)`, `line(Point, Point, f64, Rgba)`, `push_clip(Rect)`, `pop_clip()`은 모두 Result<()>다. Rgba는 sRGB 네 바이트다. 반지름은 0과 짧은 변 절반 사이로 제한한다. 비유한 값·음수 크기·양수가 아닌 선 폭은 Invalid다. 빈 채움은 생략하고 빈 클립은 전부 가린다.
- 배율 → 높이만큼 이동 → y 반전을 비트맵에 한 번 적용한다. 안티앨리어싱·스무딩·서브픽셀 위치·양자화의 allows와 should를 켠다. 클립은 저장·복원 65단까지다(표시 목록의 64단과 다시 그릴 조각 한 단). 경로는 매번 새로 시작한다. Canvas 종료 시 남은 저장 상태를 푼다.
- 변 200 미만·배율 1·2 외·끝점이 비유한한 사각형은 Invalid, 변 4096·화소 합 초과는 Limit, 빈 데이터나 비정상 행 길이는 Framework를 돌려주며, canvas는 기준 상태를 저장·복원해 다시 불러도 변환이 겹치지 않는다.
- 완료 조건은 홀수 폭 행에서 위·아래 색 구별, 2배 좌표, 과대 반지름 제한, 클립 복원·빈 스택 거부, 한도 초과 시 생성 호출 0회다.

### ⑤ 글꼴·조판·커서

- `Font::new(face: Face, pt: f64) -> Result<Self>`, `Font::metrics(&self) -> Result<Metrics>`, `Line::new(&Font, &str) -> Result<Line>`, `Line::metrics(&self) -> Result<Metrics>`. 시스템·강조·기울임(Slanted, 시스템 글꼴에 `c = -0.2` 기울임 행렬 적용. Core Text가 이 행렬을 위아래를 뒤집는 글 행렬 뒤에 곱하므로 음수라야 오른쪽으로 눕는다, 줄 높이 동일)·고정폭, 1~256pt, 줄 64 KiB까지다. Metrics는 폭·상승·하강·행간이며 글꼴 폭은 0이다.
- 유한 CTTypesetter를 써서 전체 줄을 만든다. 무제한 옵션은 끈다. NULL은 Framework다. 글꼴과 문맥 전경색 속성을 유지한다. `Line::offset(&self, unit: usize) -> Result<f64>`, `index(&self, x: f64) -> Result<Option<usize>>`는 UTF-16 기준이다. 범위 밖·대리 쌍 내부 입력을 거부하고 kCFNotFound(-1)는 None이다.
- `Canvas::text(&mut self, &Line, Point, Rect, Rgba) -> Result<()>`는 기준선마다 글 행렬 (1,0,0,-1,x,y)을 설정하고 넘겨받은 영역 안에만 그린다. 경로·글 위치·행렬은 그래픽 상태 복원에 의존하지 않는다.
- 1~256pt 밖·비유한 글꼴 크기와 비유한 좌표는 호출 전에 Invalid, 65,536바이트 초과는 CF 호출 전에 Limit이며, 비유한·음수 지표, 비유한 오프셋, 범위 밖 인덱스 반환은 Framework다.
- 완료 조건은 빈 줄, 한글·영문 혼합 양의 폭, 끝 대리 쌍 내부 거부, 조판 실패 전달, 연속 두 줄의 독립된 기준선이다.

### ⑥ ImageIO PNG·JPEG

- `Bitmap::png(&self) -> Result<Vec<u8>>`. 이미지 스냅숏을 가변 CFData의 public.png 목적지에 한 장 추가한다. 추가 메타데이터 없이 Finalize 성공과 양의 길이·유효 주소를 확인한 뒤 복사한다. 실패 경로도 역순으로 해제한다.
- 완료 조건은 PNG 서명·화소 크기·상하 색 왕복, 생성 실패·Finalize 거짓·빈 결과가 모두 Framework인 것이다.
- `apple::picture::thumbnail(bytes, width_pt)`은 20,000,000바이트 이하에서 PNG·JPEG 서명을 보고, PNG는 `IEND`까지의 청크 CRC를, JPEG는 끝 표식이 있는지를 확인한다(뒤에 덧붙은 바이트는 읽지 않는다). 첫 디코딩 전 `CGImageSourceSetAllowableTypes`를 프로세스당 한 번 호출하고 `OnceLock`에 실패까지 저장한다. 실패하면 디코딩하지 않는다. 허용 목록은 public.png와 public.jpeg다. 소스의 실제 형식도 대조한다.
- `CGImageSourceCopyPropertiesAtIndex`로 첫 장의 가로·세로가 각각 1~10,000px인지 먼저 확인한다. 회전을 반영한 720×2,000pt 안의 표시 폭에 맞춰 긴 변을 2배까지 올림하고 `CGImageSourceCreateThumbnailAtIndex`에 회전과 즉시 캐시를 지정한다. 원본 디코딩 함수는 쓰지 않는다. `Picture`는 축소본 CGImage를 소유하며 스레드 사이로 옮긴다. `Canvas::picture`는 사각형 안에서만 세로축을 뒤집어 그린다.

### ⑦ 앱·창·뷰 감싸개

- `Application::new(&Main) -> Result<Application>`, `run(&self, &Main, Rc<dyn Delegate>) -> Result<()>`. Delegate의 `launched(&self, &Main)`, `terminating(&self, &Main)`, `quit_on_close(&self, &Main) -> bool`을 연결한다. 대리자를 종료까지 소유한다.
- `Window::new(&Main, Size, Size, Rc<dyn View>) -> Result<Window>`, `show(&self, &Main) -> Result<()>`, `redraw(&self, &Main, Rect)`. `redraw`는 뷰 경계와 겹치는 부분만 다시 그리도록 요청하고 겹치지 않으면 요청하지 않는다. 크기는 초기·최소 콘텐츠 순이다. 스타일 0x0F, Buffered, `setReleasedWhenClosed:NO`를 호출한다. 첫 응답자로 뷰를 지정한다.
- View의 `draw(&self, &Main, &mut Canvas<'_>, Rect)`, `changed(&self, &Main, Size, f64, bool)`은 더러운 영역과 크기·배율·다크 여부를 받는다. flipped·레이어 기반 뷰에 요청 시 다시 그린다. currentContext는 drawRect 안에서만 빌리고 놓지 않는다.
- 뷰에 `setClipsToBounds:YES`를 설정하고 더러운 영역과 뷰 경계의 교집합만 `draw`에 넘긴다. 교집합이 비면 호출하지 않는다.
- 대리자 클래스에는 `NSApplicationDelegate` 프로토콜을 붙이지 않는다. macOS 15의 AppKit에는 이 프로토콜의 런타임 정보가 없어 `objc_getProtocol`이 NULL이다. AppKit은 대리자가 선택자에 응답하는지만 본다.
- `Application::new`는 sharedApplication보다 먼저 `NSApplicationCrashOnExceptions`를 참으로 등록한다(registerDefaults라 디스크에 쓰지 않는다). AppKit이 실행 고리에서 잡아 기록만 하는 Objective-C 예외도 앱을 끝낸다.
- 제어 함수로 `Application::regular(&self, &Main) -> Result<()>`(Regular 정책이 아니면 설정, 거부 시 Framework), `activate(&self, &Main)`(macOS 14 `activate`), `appearance(&self, &Main, Option<bool>) -> Result<()>`(Aqua·DarkAqua 고정 또는 시스템 따름), `stop(&self, &Main) -> Result<()>`(`stop:` 뒤 응용 프로그램 사건 게시로 실행 고리 깨움)와 `Window::title(&self, &Main, &str) -> Result<()>`(256바이트까지, 초과 시 Limit), `is_key(&self, &Main) -> bool`을 둔다.
- 창의 자리는 `Window::center(&self, &Main)`, `saved_frame(&self, &Main) -> Result<Option<String>>`, `restore_frame(&self, &Main, &str) -> Result<()>`로 다룬다. 글은 AppKit의 `stringWithSavedFrame` 그대로 창의 x·y·너비·높이와 그 화면의 x·y·너비·높이, 모두 여덟 수다. 전체 화면일 때는 None이고, 글은 양쪽 다 256바이트까지다(초과 시 Limit). 읽을 수 없는 글과 말이 안 되는 크기는 AppKit이 무시하고, 창은 최소 크기보다 작아지지 않는다. 저장한 화면이 지금과 다르면 AppKit이 지금 화면에 맞춰 옮긴다.
- 완료 조건은 대리자 형 부호화 대조, 최소보다 작은 초기값 거부, 두 번 그린 뒤 상태 동일, 닫은 뒤 이중 해제 0건, 별도 자식에서 실행 고리 안의 Objective-C 예외가 다음 동작 없이 비정상 종료하는 것이다.

### ⑪ 입력 사건·입력기 콜백

- View에 `event(&self, &Main, NativeEvent, by_hand: bool) -> Disposition`, `input(&self, &Main, InputRequest) -> Result<InputReply>`를 더한다. NativeEvent는 키·수정 키·버튼·위치·클릭 수·스크롤 두 축·정밀 여부·접촉 및 관성 단계를 값으로 복사한다. 창이 키 창이 되거나 물러나면 Focus(true)·Focus(false)를 한 번씩 보낸다. 처리 결과는 소비·입력기 해석·상위 전달 중 하나다.
- `by_hand`는 사람이 장치로 누른 것인지다. 새로 누른 키와 왼쪽 단추의 누름·뗌에서 CGEvent의 출처 프로세스(필드 41)가 0일 때만 참이고, 누르고 있어서 되풀이되는 키(`isARepeat`), 나머지 사건과 CGEvent가 없는 사건은 거짓이다. 다른 프로그램이 만들어 보낸 사건은 어느 길로 보내도 macOS가 보낸 프로세스의 번호를 찍는다. 필드를 0으로 고쳐 보내도 같다(2026-12-24 실측: `CGEventPost` 두 자리, `CGEventPostToPid`, `IOHIDPostEvent`). 접근성 동작은 사건을 만들지 않으므로 여기에 오지 않는다.
- 키 누름을 `interpretKeyEvents:`에 넘기는 동안 처음 온 `doCommandBySelector:` 하나만 그 누름의 `by_hand`를 `InputRequest::Command { name, by_hand }`에 담는다. 그 뒤의 명령과 키 누름 없이 온 명령은 거짓이다. 그동안 끼어든 메뉴 명령은 거짓이고, 그 누름을 쓰지도 못한다.
- 메뉴의 단축키는 키 누름으로 오지 않고 `performKeyEquivalent:`로 먼저 온다. 뷰가 이것을 받아 메인 메뉴에 넘기는 동안 처음 실행된 메뉴 명령 하나만 그 누름의 `by_hand`를 받는다. 그동안 온 `doCommandBySelector:`는 거짓이다. 메뉴가 받지 않으면 거짓을 돌려주어 키 누름으로 이어지게 한다. 메뉴 항목을 마우스로 고른 것은 창의 사건이 아니므로 거짓이다.
- NSTextInputClient의 필수 메서드 11개를 모두 등록한다. InputRequest와 InputReply는 각 셀렉터의 인자와 결과를 열거형으로 나눈다. 글은 NSString 또는 NSAttributedString의 평문만 64 KiB까지, 범위는 Range16, 미지정은 NSNotFound(isize::MAX)로 구별한다. actualRange는 비널일 때만 쓴다. 반환 객체는 호출자의 풀까지 살아 있어야 한다.
- `Window::to_screen(&self, &Main, Rect) -> Result<Rect>`, `from_screen(&self, &Main, Point) -> Result<Point>`, `sync_input(&self, &Main, discard: bool) -> Result<()>`은 뷰와 화면 사이에 창을 거쳐 변환하고 조합 폐기 또는 좌표 무효화를 요청한다.
- 선택자 이름은 UTF-8 256바이트까지 복사한다. 요청과 다른 종류의 답, 범위 합 넘침과 비유한 좌표가 든 답은 답 없음으로 처리한다.
- 완료 조건은 프로토콜 적합·inputContext 존재, 11개 형 부호화 일치, 두 문자열 형의 동일 결과, null 출력 인자와 잘못된 형 거부 경로, 재진입 중 중복 대여 0건, 출처 프로세스가 0인 누름과 뗌, 그리고 그런 ↩ 누름이 부른 첫 명령과 그런 단축키가 부른 메뉴 명령만 `by_hand`가 참인 것이다.

### ㉔ 메뉴·클립보드 감싸개

- `Application::menu(&self, &Main, &[MenuItem]) -> Result<()>`. 그룹·제목·동작·키·수정 키를 가진 항목 256개, 그룹과 제목당 256바이트까지다. 다시 부르면 앞 메뉴를 바꾼다. 키는 소문자·숫자·마침표·줄바꿈(`\r`, Return) 가운데 한 글자이고 Command가 있어야 한다. 빈 문자열은 키가 없는 항목이다. 마스크는 명시하고 Shift·Control·Option·Command 밖의 비트는 거부한다.
- 종료·숨기기·최소화·창 닫기는 응답자 체인의 표준 동작이다. 전체 선택·복사·잘라내기·붙여넣기와 자체 동작은 1 이상의 명령 번호를 `Delegate::command(&self, &Main, u16, by_hand: bool)`로 전달한다. `by_hand`는 ⑪이 정한다. 메뉴 항목이 아닌 것이 보낸 동작은 전달하지 않는다. 활성 상태는 메뉴에 저장하지 않고 필요할 때마다 `Delegate::enabled(&self, &Main, u16)`로 묻는다(기본은 비활성).
- AppKit이 스스로 더하는 표준 항목(모두 닫기, 받아쓰기, 이모지 및 기호 등)은 그대로 둔다. 이 항목으로 들어오는 글도 입력기 요청으로 와서 ⑪의 한도와 편집 상태의 검사를 거친다.
- `paste(&Main) -> Result<Option<String>>`, `copy(&Main, &str) -> Result<()>`. 일반 보드의 NSPasteboardTypeString 전역 값만 쓴다. 평문 부재는 None, 변환·쓰기 실패는 오류다. 사용자 입력의 복사·잘라내기는 원문을 전달한다. 진단에 글을 남기지 않는다. ③의 4 MiB 한도를 적용하고 변환을 마친 뒤 clearContents와 setString을 호출한다.
- `save_file(&Main, prompt: &str, name: &str) -> Result<Option<PathBuf>>`는 NSSavePanel에 처음 이름과 호출자가 지정한 단추 문구를 설정하고 폴더 만들기를 허용한다. 취소와 경로 검사는 choose_folder와 같다.
- `choose_folder(&Main, prompt: &str) -> Result<Option<PathBuf>>`. `NSOpenPanel`로 단일 폴더를 고르며 `runModal`이 1일 때만 파일 URL의 절대 경로(NUL 없음, 1,023바이트 이하)를 돌려주고 취소는 None, 위반은 `Invalid("folder")`다.
- `choose_files(&Main, prompt: &str) -> Result<Vec<PathBuf>>`는 같은 패널로 파일을 여럿 고른다. 50개까지이고 경로 검사는 choose_folder와 같다. 취소는 빈 목록이다.
- `reveal(&Main, &Path) -> Result<()>`는 `NSWorkspace`의 `activateFileViewerSelectingURLs:`로 Finder에서 그 파일을 고른 채 보인다. 파일을 열지 않는다.
- 뷰는 파일 주소(`NSPasteboardTypeFileURL`)를 끌어 놓는 곳으로 등록한다. 끄는 동안과 놓기 직전에 `View::takes_files(&self, &Main) -> bool`을 물어 참이면 복사로 받고, 놓으면 `files(&self, &Main, Vec<PathBuf>, Point) -> bool`을 한 번 부른다. 자리는 뷰 좌표다. 파일이 아닌 주소는 빼고, 50개를 넘거나 경로가 잘못되면 받지 않는다. 한글 이름은 macOS가 나눠 적은 꼴(NFD)로 온다.
- 완료 조건은 Shift 마스크 구별, nil 제목 전달 0회, 중복 명령 거부, 합성 보드의 평문 부재·한도 양쪽·쓰기 실패, 가짜 끌기 정보로 보낸 파일이 받는 동안에만 자리와 함께 한 번 오는 것이다. 일반 시험은 실제 보드를 바꾸지 않는다.

### ㉕ 알림·Dock 배지

- `ask_for_notices()`는 알림 허용을 묻는다. 이미 답했으면 macOS가 다시 묻지 않는다. `notify(이름, 제목, 글)`은 알림 하나를 바로 보낸다. 같은 이름의 것은 새것이 갈음한다. 둘 다 어느 스레드에서나 부르고 기다리지 않는다.
- 앱 번들 밖에서 알림 센터를 부르면 예외가 나서 프로그램이 끝난다. 그래서 실행 파일이 `.app` 안에 있고 번들 이름이 있을 때만 부르고, 아니면 `Unsupported`다.
- 답을 받는 자리에는 아무 일도 하지 않는 정적 블록 하나를 넘긴다. 블록의 생김새와 서명은 시스템의 블록 함수로 대조한다.
- `badge(&Main, 수)`는 Dock의 아이콘에 수를 적고, 0이면 지운다. 알림 센터를 쓴 앱은 배지까지 허용받아야 보인다. 허용받지 않은 채 알림을 하나 보내기만 해도 macOS가 배지를 숨긴다(2026-12-25 실측). 알림 센터를 쓰지 않는 앱의 배지는 늘 보인다.

### ㉖ 접근성

- 창의 내용 뷰가 `accessibilityChildren`·`accessibilityHitTest:`·`accessibilityFocusedUIElement`에 답한다. 물을 때마다 `View::asked(&self, &Main)`를 먼저 부르므로, 바깥은 그때 `Window::describe(&self, &Main, &[AxNode]) -> Result<()>`로 지금 화면을 알린다. 아무도 묻지 않으면 객체를 하나도 만들지 않는다.
- `AxNode { key, role, subrole, label, help, value, frame, enabled, focused, selected, modal, open, level, index, chosen, children }`는 플랫폼의 역할 이름(`AXButton` 등)과 뷰 좌표의 자리를 담은 값이다. `value`는 `AxValue::{Nothing, Number, Text}`이고, `chosen`은 글 안의 고른 범위(UTF-16)다.
- 노드마다 `NSAccessibilityElement`의 하위 클래스 객체 하나다. 같은 `key`는 `describe`를 다시 불러도 같은 객체라 VoiceOver의 커서가 튀지 않는다. 사라진 객체는 부모를 떼어 더는 동작을 전하지 않는다. 부모는 약한 참조라 서로 붙잡지 않는다.
- 자리는 부모 안의 좌표로 적고 macOS가 화면 좌표로 바꾼다. 그래서 창을 옮겨도 맞는다.
- 누르기·초점 옮기기·펼치기는 `View::act(&self, &Main, AxKey, AxAct) -> bool`로 한 번 전한다. 마우스나 키 사건을 만들지 않는다. 값을 쓰는 길은 없다.
- 글 칸은 글자 수, 고른 범위와 글, 범위의 글, 줄과 범위 사이의 변환에 답한다. 모두 UTF-16으로 센다. 넘치거나 글자 중간을 가르는 범위에는 빈 값으로 답한다. 줄은 줄바꿈으로 나눈 것이다.
- `Window::tell(&self, &Main, AxNews)`는 `Layout`·`Focus`·`Value`·`Chosen`을, `announce(&self, &Main, &str)`는 읽어 줄 글을 알린다. `has_reader(&Main) -> bool`은 VoiceOver가 켜져 있는지다.
- 깊이는 20까지이고 `key`가 겹치면 `Invalid`다. 이름과 형은 C 탐침으로 SDK와 견준다.
- 완료 조건은 시험 프로세스 안에서 `objc_msgSend`로 물은 역할·이름·값·자리·초점·자식·범위의 글이 기대와 같은 것, 누르기가 한 번만 가는 것, 사라진 객체와 닫은 창의 객체가 아무 일도 하지 않는 것이다.
