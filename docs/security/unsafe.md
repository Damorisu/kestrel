# unsafe 대장

각 unsafe 사용 지점에서 지켜야 하는 불변식을 한 행씩 적는다.

| 파일 | 함수 | 순번 | 불변식 |
| --- | --- | --- | --- |
| crates/kestrel-sys/src/lib.rs | - | 1 | Darwin __error는 호출 스레드 전용 errno의 정렬된 int 포인터를 반환한다. |
| crates/kestrel-sys/src/lib.rs | errno | 1 | 현재 스레드의 errno 주소를 얻고 다른 스레드에 넘기지 않는다. |
| crates/kestrel-sys/src/lib.rs | errno | 2 | 직전에 받은 유효한 스레드 지역 int 한 개만 즉시 읽는다. |
| crates/kestrel-sys/src/lib.rs | clear_errno | 1 | 현재 스레드에 살아 있는 errno 주소만 얻는다. |
| crates/kestrel-sys/src/lib.rs | clear_errno | 2 | 정렬된 스레드 지역 int 한 개에 0을 즉시 쓴다. |
| crates/kestrel-sys/src/time.rs | - | 1 | arm64 Darwin의 time_t는 i64이며 tm과 timespec 출력 크기와 정렬은 C 탐침과 대조한다. |
| crates/kestrel-sys/src/time.rs | local_offset | 1 | 호출 동안 정렬된 i64와 별개의 독점 56바이트 8정렬 출력을 유지하며 공유 zone 포인터는 읽지 않는다. |
| crates/kestrel-sys/src/time.rs | monotonic_raw | 1 | 호출 동안 이 스레드만 쓰는 8정렬 16바이트 timespec을 넘긴다. |
| crates/kestrel-sys/src/random.rs | - | 1 | Darwin getentropy는 size_t 길이만큼만 쓰고 포인터를 보관하지 않는다. |
| crates/kestrel-sys/src/random.rs | fill | 1 | 호출 내내 독점한 1~256바이트 가변 조각의 시작과 정확한 길이를 넘긴다. |
| crates/kestrel-sys/src/tests.rs | - | 1 | umask는 정수 mode_t만 받아 커널의 생성 마스크를 변경하며 사용자 메모리에 접근하지 않는다. 전용 자식에서만 부른다. |
| crates/kestrel-sys/src/fs.rs | - | 1 | arm64 Darwin ABI의 mode_t는 u16, 가변 모드는 unsigned int다. fsync는 정수 fd로 커널에 동기화만 요청하며 사용자 메모리를 받지 않는다. |
| crates/kestrel-sys/src/fs.rs | open_fd | 1 | 호출 내내 불변인 NUL 종단 바이트열과 유효한 부모 또는 AT_FDCWD를 쓰며 모드는 c_uint로 전달한다. |
| crates/kestrel-sys/src/fs.rs | open_fd | 2 | 성공한 openat의 새 fd를 외부에 노출하기 전에 한 번만 소유한다. |
| crates/kestrel-sys/src/fs.rs | regular | 1 | fd를 소유한 채 호출 동안 독점한 8정렬 144바이트 stat에만 출력한다. |
| crates/kestrel-sys/src/fs.rs | create_dir | 1 | 부모 fd를 유지하면서 호출 내내 불변인 NUL 종단 한 성분과 u16 모드를 넘긴다. |
| crates/kestrel-sys/src/fs.rs | remove | 1 | 부모 fd와 NUL 종단 이름을 호출이 끝날 때까지 유지하고 바이트를 수정하지 않는다. |
| crates/kestrel-sys/src/fs.rs | move_to | 1 | 두 부모 fd와 두 NUL 종단 이름을 배타적 이동 호출 내내 유지하며 이름은 읽기 전용이다. |
| crates/kestrel-sys/src/fs.rs | move_to | 2 | 두 부모 fd와 두 불변 NUL 종단 바이트열은 renameat이 돌아올 때까지 살아 있다. |
| crates/kestrel-sys/src/fs.rs | entries_up_to | 1 | 독립적으로 연 디렉터리 fd는 성공한 경우에만 스트림으로 소유권을 한 번 이전한다. |
| crates/kestrel-sys/src/fs.rs | stat_at | 1 | 부모와 불변 NUL 종단 이름을 유지하며 독점 8정렬 144바이트 stat에만 출력한다. |
| crates/kestrel-sys/src/fs.rs | next | 1 | 이 스레드가 보유한 열린 스트림을 독점 대여하며 이전 레코드 대여는 끝났다. |
| crates/kestrel-sys/src/fs.rs | next | 2 | 성공한 readdir의 현재 레코드 안에서 대조한 d_type 위치의 한 바이트를 다음 호출 전에 읽는다. |
| crates/kestrel-sys/src/fs.rs | next | 3 | 현재 레코드 안의 NUL 종단 d_name을 바이트 단위로 빌린다. 스트림 독점 대여가 끝나기 전에는 재호출과 해제가 불가능하다. |
| crates/kestrel-sys/src/fs.rs | drop | 1 | 레코드 대여가 모두 끝난 뒤 공유하지 않은 유효한 스트림을 한 번만 해제한다. |
