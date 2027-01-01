# kestrel-macos 명세 (M2)

- `m2.md` 1장의 안전한 Rust 백엔드다. OS 호출과 콜백 등록은 모두 kestrel-sys의 안전한 감싸개를 쓴다.
- Result<T>의 Error는 Sys(sys 오류), Ui(ui 오류), Invalid(인자·범위·사건), Limit(한도), Clipboard(접근·쓰기 실패)다. 외부 글은 진단에 넣지 않는다. 창의 편집 실패는 직전 상태를 유지하고 이유를 상태 막대에 표시한다. 렌더 실패는 호출자에게 전달한다.

## ⑨ 공용 그리기·PNG 렌더

- `Renderer::picture_scale(size: Size) -> Result<u8>`는 정수 1pt 이상에서 배율 2, 1 순으로 각 변 10,000px 이하, 화소 합 40,000,000 이하인 첫 배율을 고른다. `picture_png(&mut self, &DisplayList) -> Result<Vec<u8>>`는 이 배율을 할당 전에 정한다.
- `Renderer::new() -> Result<Self>`, `draw(&mut self, &mut Canvas<'_>, &DisplayList, scale: f64, dirty: Rect) -> Result<()>`, `png(&mut self, &DisplayList, scale: u8) -> Result<Vec<u8>>`. Canvas는 sys의 빌린 대상이다. 목록에서 논리 크기를 읽는다. PNG는 정수 200~4096pt, 배율 1·2, 화소 합 40,000,000까지다. 생성 전에 검사한다.
- `CoreMeasure::new() -> Result<Self>`는 ui의 Measure를 구현한다. 글꼴은 CTFont의 System·EmphasizedSystem·기울인 System(Slanted)·UserFixedPitch를 쓴다. 한글 대체는 Core Text에 맡긴다. 줄 높이는 기준 글꼴 상승·하강·행간 합의 1.25배를 올림한다. 섞인 글의 실제 행간으로 행 위치를 바꾸지 않는다.
- x는 문자소 경계를 확인하고 utf16::from_utf8_offset으로 바꿔 Line에 묻는다. hit는 Line의 UTF-16 결과를 to_utf8_offset으로 바꾸고 내부 위치라면 양쪽 문자소 경계의 x를 비교한다. 대리 쌍 내부는 이 조회에 한해 to_utf8_offset_floor로 앞 경계를 찾는다. 빈 줄은 0, 비어 있지 않은 줄의 조회 실패는 Measure 오류다.
- 글꼴·크기·글이 같은 줄은 프레임 안에서 재사용한다. 최대 512줄·글 합 4 MiB, 오래 쓰지 않은 순으로 비운다. 조판 거부는 창에서 ‘표시할 수 없는 글’로 한 번 대체하고 편집을 막는다. 대체도 실패하거나 PNG를 만드는 중이면 오류다. 목록 한도 초과에는 대체하지 않는다.
- 창은 이미 뒤집힌 pt 문맥을 빌린다. PNG는 sys ④ 비트맵에서 Canvas를 얻어 **같은 draw**를 부른 뒤 ⑥으로 인코딩한다. 창에서 배율이나 y 반전을 다시 적용하지 않는다. 첫 명령은 불투명 전체 배경이다. 명령 순서를 보존하며 클립은 저장·복원하고 글 행렬은 줄마다 재설정한다. 1화소 선은 폭 1/scale, 중심은 화소 중앙에 둔다.
- `Picture`는 클립과 바뀐 곳에 닿을 때 sys의 그림인지 확인하고 `Canvas::picture`로 그린다. 창과 `--render`·`cargo xtask render`의 PNG가 같은 길을 쓴다. 다이어그램의 SVG에는 넣지 않는다.
- `Polygon`은 점을 감싼 네모로 클립과 변경 영역을 검사한 뒤 `Canvas::polygon`으로 채운다.
- `draw`는 `dirty` 안에만 그리고, 거기에 닿지 않는 명령은 건너뛴다. 같은 자리를 부분으로 그리든 전체로 그리든 결과가 같도록 두 가지를 맞춘다. 클립은 가까운 화소 경계로 옮긴다. 기운 1화소 선은 폭을 1.01화소로 한다. Core Graphics는 정확히 1화소인 기운 선을 따로 그리는데, 그 방법은 클립 가장자리에 닿은 선을 자르지 않고 가장자리를 따라 눌러 긋는다.
- 경계: 창은 draw 직후 Renderer::fallback_used()가 참이면 편집을 막는다. draw의 배율은 1/scale이 유한한 양수만 받고, 첫 명령은 radius 0·알파 255로 전체 크기를 덮는 Fill이어야 한다. PNG는 비정수·200pt 미만·배율 1·2 밖이 Invalid, 4096pt·화소 합 초과가 Limit이며, 1화소 선은 width가 1.0일 때 폭 1/scale과 수평·수직 축 화소 중앙((v*scale).floor()+0.5)/scale을 적용한다. CoreMeasure의 대리 쌍 내부 hit은 to_utf8_offset_floor로 찾은 문자가 속한 문자소의 양쪽 경계 x를 비교(동률 앞)한다.
- 완료 조건
  1. 고정 목록을 두 경로로 보내면 그리기 호출 순서와 pt 인자가 같다. 위·아래가 다른 색인 장면에서 클립 밖 색이 보존된다.
  2. 960×600, 1440×900, 2560×1440pt를 각각 1·2배로 순차 실행한다. 디코딩한 폭·높이는 각 변에 배율을 곱한 값이다. 평탄한 영역의 sRGB 채널은 기대값에서 ±1 이내, 알파는 255다. 허용차는 시험 기준이며 OS 간 실측값은 아니다.
  3. 채움·선·글·이모지와 중첩 클립을 섞은 무작위 장면을 고쳐 가며 바뀐 곳만 그린 비트맵과 전체를 그린 비트맵을 견준다. 채널의 차이는 기운 선이 없으면 4, 있으면 48 이내다. 뒤의 값은 Core Graphics가 클립마다 기운 가장자리를 조금 다르게 계산하는 몫이다.
  4. 한글·라틴·NFD·결합 악센트·끝 비BMP에서 삽입점이 문자소 경계다. 글꼴별 빈 줄과 혼합 줄 높이가 같다. 조판 실패를 주입해 대체 1회와 PNG 오류를 확인한다.

## ⑩ 앱 수명·창 연결

- `run(options: WindowOptions, client: Box<dyn Client>) -> Result<()>`. WindowOptions는 초기·최소 Size와 선택적 외관 강제값이다. Client의 `frame(&self, Size, dark: bool, &dyn Measure) -> Result<DisplayList>`는 입력 처리와 독립이다. ⑬에서 `event(&mut self, Event, &dyn Measure) -> Result<bool>`, `editor(&self) -> Option<EditorSnapshot>`을 더한다. true면 다시 배치해 바뀐 곳을 그린다.
- 메인에서 Main 획득과 풀 생성을 마친 뒤 sharedApplication, 필요하면 Regular 설정, 대리자 설치, run 순이다. 시작 통지에서 창 하나와 flipped 뷰를 만들고 첫 응답자·키 창을 확인한 뒤 activate한다. 앱·창·뷰는 강한 참조 순환을 만들지 않는다.
- effectiveAppearance에서 Aqua·DarkAqua를 판정한다. viewDidChangeEffectiveAppearance와 viewDidChangeBackingProperties, 크기 변경 때 외관·배율·영역을 갱신하고 캐시를 비운 뒤 전체를 다시 그리도록 요청한다. 배치는 늘 전체 콘텐츠 크기로 한다.
- 다시 그릴 때는 새 목록을 만들어 화면의 목록과 견주고 바뀐 곳만 요청한다. 바뀐 곳이 없으면 요청하지 않는다. macOS는 요청한 조각들을 감싸는 사각형 하나로 그리기를 부른다. 그 사각형이 요청한 조각들을 감싼 것과 같고 조각이 성기면(`Areas::is_sparse`) 조각만 그리고, 아니면 그 사각형을 한 번에 그린다. 창 크기의 그리기는 늘 전체다. 그리기는 화면의 목록을 쓰고, 아직 없을 때만 새로 만든다.
- 사용자의 사건·명령·폴더 열기는 바로 다시 그린다. `tick`이 바꾼 것은 앞의 자동 갱신에서 0.1초가 지난 뒤에 그린다. 요청한 조각이 아직 그려지지 않았으면(가려지거나 최소화한 창) 1초까지 기다린다. 기다리는 동안 바뀐 것은 다음 갱신에 함께 나온다.
- 마지막 창을 닫으면 종료한다. applicationWillTerminate에서 새 작업을 막고 대리자 연결·보류 작업을 정리한다. terminate가 main으로 돌아온다고 가정하지 않는다. 화면 밖 실행은 앱·창·사건 고리를 만들지 않는다.
- Client의 `requested(&mut self) -> Option<u16>`(기본 None)는 사건을 처리한 뒤마다 한 번 묻는다. 번호가 있으면 콜백이 끝난 다음 차례에 메뉴에서 고른 것과 같은 길로 한 번 실행한다. 팔레트의 ‘볼트 열기’처럼 창이 처리하는 명령을 화면 안에서 고를 때 쓴다. 예약하지 못하면 `rejected`로 알린다.
- Client의 `wake`·`tick`·`folder`·`closing` 기본 메서드를 제공한다. 시작·사건·명령·폴더·`tick`·그리기 뒤마다 `wake`를 묻고, 미뤄 둔 자동 갱신이 있으면 둘 중 이른 때를 쓴다. 걸린 시계가 없거나 1ms 넘게 앞당겨야 할 때만 `later`를 건다. 앞지른 시계가 있으면 먼저 건 시계는 울려도 아무 일도 하지 않는다. `tick`은 `wake`보다 이르게 불릴 수 있고, `Ok(false)`가 아니면 다시 그린다. 종료 시 클라이언트를 놓기 전에 `closing`을 한 번 부른다.
- Client의 `badge(&self) -> usize`(기본 0)는 Dock에 보일 수다. `wake`를 묻는 때마다 함께 묻고 바뀌었을 때만 적는다.
- 창은 화면 가운데에 만든다. Client의 `placement(&self) -> Option<String>`(기본 None)이 여덟 수로 된 자리를 주면 창을 보이기 전과 `folder`가 성공한 뒤에 그 자리로 옮긴다. 수가 여덟 개가 아니거나 유한하지 않으면 옮기지 않는다. 저장한 화면이 지금 화면과 다르면 창을 지금 화면 안으로 들이고, 다 들어가지 않으면 왼쪽 위를 보인다. 같은 화면이면 밖으로 걸친 창도 그대로 둔다.
- `placed(&mut self, Option<String>)`(기본 빈 동작)는 지금 자리를 알린다. `folder`를 부르기 직전과 종료할 때 `closing`보다 먼저 한 번씩 부르며, 전체 화면이면 None이다.
- 경계: 초기·최소 크기가 0 이하이거나 초기 크기가 최소보다 작으면 Invalid이며, `frame`이 넘긴 크기와 다른 목록을 돌려주면 Invalid로 실패 처리한다. 다시 그리려고 부른 `frame`이 실패하면 화면을 그대로 두고, 그리기가 실패하면 앞서 성공한 목록을 다시 그린다. 첫 성공 전 실패나 창 생성·제목·표시 실패는 오류를 보관하고 `stop`으로 고리를 멈춰 `run`이 그 오류를 돌려준다. 중복 시작·종료 통지와 종료 뒤의 변경·그리기는 무시한다.
- 완료 조건은 가짜 대리자에서 시작·종료 각 1회, 반복 draw에 `frame` 1회, 한 줄이 바뀌면 그 줄만 요청, 계속 바뀌는 화면의 갱신이 1초에 10번(보이지 않는 창은 1번), 키 입력은 그 사이에도 즉시 반영, 배율 변경 후 같은 pt 배치와 새 선 폭, 실패한 시작의 오류 전달이다. 실창 활성화·닫기는 ⑭에서 확인한다.

## ⑬ 사건 변환·한글 IME

- Client의 `touched(&mut self, by_hand: bool)`(기본은 아무것도 하지 않음)는 `event`와 `command` 바로 앞뒤에 부른다. 앞에서는 그 사건이 사람이 장치로 누른 것인지를, 뒤에서는 늘 거짓을 넘긴다. 편집 중에 누른 키는 입력기를 거쳐 선택자 명령으로 오므로(예: ↩는 `insertNewline:`) 요청의 `by_hand`를 넘긴다. 메뉴 명령에는 단축키를 사람이 눌렀을 때만 참을 넘긴다. 글 넣기·조합·메뉴에서 온 글 변경에는 거짓이다.
- Client에 더하는 메서드는 `event`(기본 Ok(false)), `editor`(기본 None), `rejected(&mut self, &Error)`(기본은 아무것도 하지 않음)다. 입력기가 보낸 변경을 거부하면 상태를 그대로 두고 이유를 `rejected`로 알린 뒤 다시 그린다. 상태 막대 표시는 ㉖에서 한다. 잘못된 조회는 알리지 않는다. `EditorSnapshot::new(&EditState, Font, Rect, f64, f64) -> Result<Self>`는 입력 영역·기준선·가로 이동을 뷰 좌표로 받는다. `EditorSnapshot::lines(self)`는 여러 줄 편집기에서 `Insert`의 한 줄 미리 적용을 생략하되 범위·`Mark` 확인은 유지한다.
- Ime는 뷰 좌표만 쓴다. 창이 요청 전에 from_screen, 응답 뒤에 to_screen을 적용한다. 편집 이외의 확정·취소·탭·상하·쪽 이동(선택 확장 포함) 명령은 Event::Key 누름 한 건이며, 줄·문서·단어 이동과 삭제·전체 선택은 `Edit::{Move,DeleteTo,SelectAll}`로 바꾼다.
- 부분 문자열은 끝만 글 길이로 자르고 넘침이나 문자소 내부 경계는 nil이다. 알 수 없는 스크롤 단계, 글자가 없는 키와 기능 키(U+F700~F8FF)는 사건을 전달하지 않고 상위로 넘긴다.

- `translate(NativeEvent) -> Result<Option<Event>>`, `Ime::handle(&EditorSnapshot, InputRequest, &dyn Measure) -> Result<(InputReply, Option<Event>)>`. EditorSnapshot은 현재 글·선택·조합·글꼴·뷰 안 입력 영역·기준선·가로 이동량의 불변 사본이다. 변경 요청은 검증한 Event::Edit로 만들어 Client에 한 번 전달한 뒤 다음 조회 전에 사본을 갱신한다. sys에는 결과 값만 돌려준다.
- 마우스는 locationInWindow에서 뷰로 변환한다. 스크롤은 정밀하면 pt, 휠이면 행 단위로 보내고 ui에서 행 높이를 한 번 곱한다. 콘텐츠 위치는 전달된 델타를 뺀 값이다. 시스템의 자연 스크롤을 다시 반전하지 않는다. phase와 momentumPhase를 구분한다. 비유한 값은 거부한다.
- 메뉴가 소비한 키는 재처리하지 않는다. keyDown은 편집 중이면 interpretKeyEvents, 그 밖은 초점 대상 순이다. 입력기에 넘긴 키의 characters를 직접 삽입하지 않는다. 입력기 호출 전 Client 대여를 푼다.
- 모든 NSRange는 UTF-16 단위다. 시작과 길이 합을 검사하고 kestrel-text의 utf16::range_to_utf8을 쓴다. 역변환은 두 끝에 from_utf8_offset을 적용한다. 대리 쌍·문자소 내부, 넘침, 범위 밖은 거부한다. 편집에 내림 변환을 쓰지 않는다.

| 필수 요청 | 처리 |
|---|---|
| setMarkedText:selectedRange:replacementRange: | 새 글 안의 상대 선택과 기존 글 안의 교체 범위를 분리해 Mark로 보낸다 |
| insertText:replacementRange: | Insert로 확정한다. 두 교체 요청에서 NSNotFound는 조합 우선, 없으면 선택이다 |
| unmarkText | 현재 글을 유지하고 조합 표시만 푼다 |
| selectedRange | 전체 글 기준 선택을 반환한다 |
| markedRange·hasMarkedText | 조합이 없으면 (NSNotFound, 0)과 false다 |
| doCommandBySelector: | 삭제·이동·선택·확정·취소 명령만 해석한다. 알 수 없는 선택자를 직접 호출하지 않는다 |
| attributedSubstringForProposedRange:actualRange: | 유효한 부분만 속성 없는 문자열로 반환한다. 잘못된 범위는 nil이다 |
| validAttributesForMarkedText | 빈 배열을 반환한다 |
| firstRectForCharacterRange:actualRange: | 시작점 x에서 가로 이동량을 빼고 입력 원점을 더한다. 폭 1pt·행 높이의 커서 사각형을 뷰→창→화면으로 바꾸고 실제 범위는 시작점 길이 0이다 |
| characterIndexForPoint: | 화면→창→뷰 역변환 뒤 hit 결과를 UTF-16으로 돌려준다. 입력 영역 밖은 NSNotFound다 |

- 초점 입력이 없거나 조회가 불가능하면 범위는 (NSNotFound, 0), 사각형은 영, 글은 nil이다. actualRange가 있으면 실제 결과 또는 미발견을 쓴다. 조합 표시가 있으면 클릭·초점 이동 시 조합을 확정하고 discardMarkedText로 맞춘다. 조합 표시 없이 앞 글자를 바꿔 넣는 두벌식은 키마다 선택 범위를 다시 물으므로 알리지 않는다. 창이 키 창에서 물러날 때도 같다. NativeEvent::Focus는 Event::Focus로 바꾸어 Client에 전달한다. 스크롤·창 이동 뒤 invalidateCharacterCoordinates를 부른다.
- 완료 조건
  1. 합성 사건으로 버튼·수정 키·클릭 수·휠 한 칸·정밀 0.5pt·관성 종료가 보존된다. 알 수 없는 사건은 None이다.
  2. 비BMP 뒤 한글을 두 번 갱신하고 확정해 중복 삽입이 없다. 명시 교체가 조합보다 우선한다. NSNotFound와 kCFNotFound를 구분하고 잘못된 범위에서 상태는 불변이다.
  3. 음수 화면 원점과 가로 이동이 있는 후보 위치를 양방향 변환해 같은 삽입점을 얻는다. 실제 두벌식·한자 후보·방향키·Backspace·클릭은 중간 관문에서 별도 확인한다.

## ㉕ 단축키·편집 명령

- Client에 더하는 메서드는 `bindings(&self) -> Vec<Binding>`(기본 빈 목록), `command(&mut self, u16, &dyn Measure) -> Result<()>`(기본 아무것도 하지 않음), `copied(&self) -> Option<String>`(기본은 편집 중인 글의 선택, 선택이 비면 None)다. Binding은 명령 번호·메뉴·제목·키·수정 키·활성 여부다. `app.md`의 표에서 메뉴와 키를 함께 만든다.
- 앱을 시작할 때 Binding 목록으로 메뉴를 한 번 만든다. 키와 수정 키가 같은 항목이 둘이면 Invalid다. Shift는 수정 키로 적는다. 키 조합은 AppKit이 keyDown 전에 메뉴에서 처리하므로 창은 keyDown에서 다시 찾지 않는다. Caps Lock은 AppKit이 비교에서 뺀다.
- 사건 뒤 `Client::save_name(&mut self) -> Option<String>`이 이름을 주면 대여를 풀고 주 큐에서 저장 패널을 연다. 종료하지 않았으면 취소·실패도 `Client::save_path(&mut self, Result<Option<PathBuf>>, dark: bool, &dyn Measure)`에 전달하고 다시 그린다.
- Client의 `takes_files(&self) -> bool`(기본 거짓)이 참인 동안에만 파일을 받는다. 끌어 놓은 파일과 ‘파일 첨부’(`ATTACH`)로 고른 파일은 조합을 확정한 뒤 `files(&mut self, Vec<PathBuf>, Option<Point>, &dyn Measure) -> Result<()>`로 한 번 준다. 자리는 끌어 놓았을 때만 있다. 실패는 `rejected`로 알린다.
- 사건 뒤 `Client::reveal(&mut self) -> Option<PathBuf>`(기본 None)이 경로를 주면 Finder에서 그 파일을 보인다.
- 종료·숨기기·최소화·닫기·전체 선택·복사·잘라내기·붙여넣기·볼트 열기(`OPEN_FOLDER`)·프로젝트 열기(`OPEN_PROJECT`)·저장소 복제(`CLONE_INTO`)·파일 첨부(`ATTACH`)의 번호는 `Binding::QUIT` 등으로 정해 둔다. 앞의 넷은 AppKit이 처리하고 뒤의 여덟은 창이 처리한다. 나머지 번호는 Client::command로 한 번 보낸다. 활성 여부는 메뉴를 열거나 키를 누를 때마다 bindings에서 다시 읽고, 등록하지 않았거나 비활성인 번호는 실행하지 않는다. `OPEN_FOLDER`·`OPEN_PROJECT`·`CLONE_INTO`는 대여를 푼 채 그 이름(‘볼트 열기’·‘프로젝트 열기’·‘여기에 복제’)으로 `choose_folder`를 불러 취소·종료를 무시하고 실패는 `rejected`, 선택 경로는 명령 번호와 함께 Client의 `folder(id, path, measure)`에 준 뒤 다시 그린다.
- 명령을 실행하기 전에 조합을 확정한다. 명령이 실패하면 이유를 `rejected`로 알리고 다시 그린다.
- 붙여넣기는 명령을 받았을 때만 평문을 읽는다. 4 MiB를 넘으면 Limit이고, 글이 없거나 변환 결과가 비면 아무것도 하지 않는다. 한 줄 편집기는 ui ㉒의 single_line으로 바꾼 글을, 여러 줄 편집기는 원문 그대로를 입력기 확정과 같은 길로 Insert 한 건으로 보낸다. 거부하면 상태를 유지하고 이유를 알린다.
- 복사는 copied의 글을 그대로 쓴다. 잘라내기는 쓰기에 성공한 뒤에만 선택을 지운다. M2의 복사와 잘라내기는 사용자가 입력한 원문과 고정 명령 이름만 다룬다. 에이전트·노트에서 온 글의 비밀값은 M6부터 T-11에 따라 가린다. 입력 글은 진단에 남기지 않는다.
- Shift와 함께 누른 줄 처음·끝 이동은 그곳까지 선택을 넓힌다.
- 완료 조건은 명령 1회 실행, 비활성·미등록 무시, 조합 확정 뒤 실행, 메뉴 항목의 키와 Shift 구분, 중복 키 거부, 빈 보드·접근 실패·4 MiB 경계·입력 한도 초과·줄바꿈·탭 변환, 제어·방향 제어 문자 거부, 합성 선택 원문과 보드의 일치, 잘라내기 실패 시 선택 보존, 진단에 원문 0건이다. 일반 시험은 실제 보드를 바꾸지 않는다. 메뉴와 키의 실제 연결은 ㉖의 실창에서 확인한다.
## ㉖ 접근성

- Client에 `access(&mut self, Size, &dyn Measure) -> Result<Option<ax::Tree>>`(기본 None), `act(&mut self, ax::Key, ax::Action, &dyn Measure) -> Result<Option<&'static str>>`(기본 None), `told(&self) -> Option<String>`(기본 None)을 더한다.
- 누가 접근성으로 묻기 전에는 `access`를 부르지 않는다. 물으면 트리를 만들어 창에 알리고, 그 뒤로는 화면을 다시 그릴 때마다 트리를 다시 만들어 달라졌을 때만 알린다. 마지막으로 물은 지 30초가 지나고 VoiceOver가 꺼져 있으면 객체를 비우고 처음 상태로 돌아간다. 창의 크기가 바뀌면 콜백이 끝난 다음 차례에 다시 만든다.
- 역할은 이렇게 옮긴다: 도구 막대 `AXToolbar`, 단추 `AXButton`, 탭 `AXTabGroup`과 `AXRadioButton`(`AXTabButton`), 목록 `AXOutline`, 행 `AXRow`(`AXOutlineRow`), 글과 표의 칸 `AXStaticText`, 제목 `AXHeading`(값은 단계), 링크 `AXLink`, 할 일 `AXCheckBox`, 입력 칸 `AXTextField`, 편집기 `AXTextArea`, 그림 `AXImage`, 경계 `AXSplitter`, 나머지 `AXGroup`.
- VoiceOver는 행의 이름이 아니라 그 안의 글을 읽으므로, 자식이 없는 행에는 이름과 오른쪽 글을 담은 `AXStaticText`를 하나 넣는다. 그 글을 눌러도 행을 누른 것과 같다. 이름이 빈 행은 넣지 않는다.
- 보호한 것에는 도움말로 ‘키보드나 마우스로 직접 눌러야 합니다’를 붙인다. 눌러도 `act`가 막고, 돌려준 글을 VoiceOver가 읽는다.
- 달라진 것에 따라 구조(`Layout`), 초점(`Focus`), 초점이 있는 글 칸의 값(`Value`)과 고른 범위(`Chosen`)만 알린다. `told`가 새 글이면 읽어 준다.
- `act` 뒤에는 사건을 처리한 뒤와 같은 길로 `requested`·`save_name`·`reveal`을 처리한다. 조합 중이면 먼저 확정한다.
- 완료 조건은 묻기 전 `access` 0회, 바뀐 것만 알림, 30초 뒤 비우기, 모든 역할의 표다. 실제 창은 다른 프로세스에서 접근성 API로 읽어 확인한다.
