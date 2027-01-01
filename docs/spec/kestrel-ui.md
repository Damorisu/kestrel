# kestrel-ui 명세 (M2·M3)

- `m2.md` 1장을 따른다. 실행 의존은 kestrel-text 하나다. 플랫폼 형과 실제 글꼴 이름을 모른다.
- Result<T>의 Error는 Invalid(수치·범위·중복 ID·구조), Limit(한도), Measure(조판 실패)다. 변경에 실패하면 직전 상태를 보존한다. Id는 화면 안에서 고유하고 프레임 사이에 안정적인 u64다.
- ⑱부터 화면에 그리는 위젯은 공통으로 `Widget::event(&mut self, &Event, Rect, &dyn Measure) -> Result<Option<Action>>`, `paint(&self, Rect, &Theme, &dyn Measure, &mut Builder) -> Result<()>`를 쓴다. 두 함수는 같은 영역을 받고 위젯은 영역을 간직하지 않는다. Action은 활성화·선택·펼침·편집·너비 변경을 대상 Id와 값으로 돌려준다. 그리기는 상태를 바꾸지 않는다.

## ⑧ 좌표·측정·표시 목록

- Point(x,y), Size(w,h), Rect(x,y,w,h)는 좌상단 원점에서 오른쪽·아래가 양수인 f64 pt다. 유한한 값만 받고 크기는 0 이상이다. 계산한 끝점도 검사한다. `Rect::contains(self, Point) -> bool`은 왼쪽·위만 포함한다. `intersect(self, Rect) -> Option<Rect>`는 면적이 없으면 None이고, `union(self, Rect) -> Rect`는 둘을 감싸는 가장 작은 사각형이다. `Size::rect(self) -> Rect`는 원점에서 시작하는 같은 크기다.
- Font는 System·Emphasis·Slanted·Mono와 1~256pt다. Measure의 `metrics(&self, Font, &str) -> Result<Metrics>`, `x(&self, Font, &str, usize) -> Result<f64>`, `hit(&self, Font, &str, f64) -> Result<usize>`는 폭·상승·하강·행간과 문자소 경계의 UTF-8 바이트 위치를 다룬다. hit는 가장 가까운 삽입점, 동률이면 앞이다.
- 시험용 Fixed는 글꼴에 관계없이 확장 문자소당 8pt, 상승 12·하강 4·행간 0이다. 빈 줄 폭과 위치는 0이다.
- `Builder::new(Size) -> Result<Self>`, `push(&mut self, Command) -> Result<()>`, `finish(self) -> Result<DisplayList>`, `DisplayList::commands(&self) -> &[Command]`, `snapshot(&self) -> String`. 완성한 목록은 불변이다.
- Command는 아래 표의 순서로 값을 가진다. Polygon의 필드 순서는 points, color다. 선 폭은 양수, 반지름은 0부터 짧은 변 절반까지다. 클립은 교집합으로 64단까지 쌓는다. 빈 스택 해제와 닫히지 않은 목록은 Invalid다.
- 클립 포함 100,000개, Text 하나 65,536바이트, 화면의 Text 합 4,194,304바이트까지다. 같은 글도 매번 센다. push 실패 뒤 finish도 실패한다. 화면에 보이지 않는 명령도 한도를 적용한다. `Builder::is_crowded(&self) -> bool`은 명령 수나 글 합이 한도의 절반을 넘었는지 알려 준다. 노트처럼 양을 미리 알 수 없는 화면은 이때 남은 조각을 그리지 않는다. `Builder::for_export(Size) -> Result<Self>`는 내보내기 전용으로 is_crowded가 항상 거짓이며 push에서 같은 한도를 검사한다.
- `visible(&str) -> Result<String>`은 C0·DEL·C1, U+061C·200E·200F·2028·2029·202A~202E·2066~2069를 대문자 4자리 `<U+XXXX>`로 표시한다. 변환 후 길이도 검사한다. Text는 이 문자가 그대로 남았으면 거부한다. 원문은 실행·링크로 해석하지 않는다.
- `exposed(&str) -> String`은 눈으로 알아볼 수 없는 글자를 `<U+XXXX>`로 적는다. CR, 폭이 다른 빈칸과 폭 없는 글자, 채움 글자, 변형 선택자, 태그 글자, 보이지 않는 수식·서식 글자다. 그림 글자를 잇거나 꾸미는 U+200D와 U+FE0F는 앞(과 뒤)이 기호일 때만 둔다. 탭·줄바꿈·보통 빈칸은 그대로다. 허용을 구하는 글처럼 한 글자도 놓치면 안 되는 곳에 `visible`보다 먼저 쓴다.
- 경계: 겹치지 않는 중첩 클립은 (0,0,0,0) 빈 클립으로 쌓고, Fixed는 65,536바이트 초과와 비유한 hit 좌표를 거부하며, 실패한 push는 목록·클립·바이트 합을 바꾸지 않고 첫 오류를 finish로 넘긴다.

### 바뀐 곳

- `DisplayList::changes(&self, before: &Self) -> Areas`는 앞 목록에서 이 목록으로 바뀔 때 다시 그려야 하는 곳이다. 크기가 다르면 전체다. 보이는 명령을 클립과 함께 차례로 견주어 사라졌거나 생겼거나 순서가 바뀐 명령의 영역을 모은다. 앞뒤의 같은 부분을 걷어 내고, 어긋난 곳부터 64개 안에서 다시 맞는 자리를 찾는다. 찾지 못하면 남은 명령을 모두 바뀐 것으로 본다. 실제로 바뀐 곳보다 넓을 수는 있어도 좁지 않다.
- `Command::Picture { rect, picture }`는 불투명한 `Rc<dyn Any>`의 동일성과 자리를 견준다. 클립 안의 사각형만 변경 영역에 든다. 스냅숏에는 자리만 적는다.
- `Command::Polygon { points: Vec<Point>, color: Rgba }`은 점 3~16개만 받는다. 변경 영역은 모든 점을 감싼 네모를 클립으로 자른 뒤 바깥쪽 정수에 맞춘다.
- `Command::area(&self, clip: Rect) -> Option<Rect>`는 명령이 화소를 남길 수 있는 영역이다. pt 단위로 바깥쪽 정수에 맞추고 클립 밖이면 None이다. 선은 폭의 절반에 1pt를 더하고, 글은 기준선 왼쪽으로 글꼴 크기만큼, 위로 두 배, 아래로 한 배, 오른쪽은 클립 끝까지로 본다. 렌더러는 글을 이 영역 안에만 그리므로 높이 쌓인 결합 문자가 밖에 자국을 남기지 않는다.
- `Areas`는 서로 겹치지 않는 사각형 묶음이며 16개까지다. `add(&mut self, Rect)`는 겹치는 것을 하나로 합치고 가득 차면 먼저 있던 것과 합친다. `list(&self) -> &[Rect]`, `around(&self) -> Option<Rect>`(모두를 감싸는 사각형), `is_sparse(&self) -> bool`(감싸는 사각형의 절반보다 적게 차지하는가)을 준다.
- 완료 조건: 같은 목록은 바뀐 곳이 없다. 한 줄만 바꾸면 그 줄만, 줄을 끼우면 끼운 줄만 나온다. 겹친 두 사각형의 순서 바꾸기와 클립 옮기기는 앞뒤 자리가 모두 나온다. 무작위 장면을 고쳐 가며 바뀐 곳만 그린 그림이 전체를 그린 그림과 같다(`kestrel-macos.md` ⑨).

### 글 스냅숏 형식

UTF-8, BOM 없이 LF로 끝낸다. 첫 줄은 `display 1 w h`다. 명령마다 아래 한 줄, 필드 사이는 ASCII 공백 하나다. 수는 소수점 아래 3자리로 최근접 반올림(동률 짝수), 음의 영은 양의 영으로 쓴다. 색은 sRGB 대문자 #RRGGBBAA다. 글은 큰따옴표로 묶고 큰따옴표와 역슬래시만 역슬래시로 이스케이프한다. Id·주소·배율·시각은 넣지 않는다.

| 명령 | 저장할 한 줄 |
|---|---|
| Picture | `picture x y w h` |
| Fill | `fill x y w h radius color` |
| Polygon | `polygon color x1 y1 x2 y2 x3 y3 …` |
| Line | `line x1 y1 x2 y2 width color` |
| Text | `text x baseline system/emphasis/slanted/mono pt color "글"` (글꼴은 하나만) |
| PushClip | `clip x y w h` |
| PopClip | `pop` |

완료 조건
1. 맞닿은 두 사각형 경계에서 오른쪽 하나만 적중한다. NaN·무한대·음수 폭은 거부한다.
2. 고정 측정기의 NFD 한 음절과 결합 악센트 한 묶음은 합계 16pt다. 내부 위치 조회는 Invalid다.
3. 각 한도 직전·정확한 값·하나 초과를 독립 시험한다. 64 KiB 글 64개는 성공하고 한 바이트 추가는 실패한다.
4. 중첩 클립, 따옴표·역슬래시, 음의 영, U+202E를 넣은 표본이 손으로 쓴 기대 문자열과 바이트 단위로 같다.

## ⑫ 사건·조합 상태

- Event는 Key(키·누름/뗌·반복·수정 키), Modifiers, Pointer(Down·Move·Drag·Up·Cancel, 위치·버튼·클릭 수), Wheel(위치·두 축·단위·접촉·관성), Edit, Focus, Command다. 수정 키는 Command·Shift·Option·Control을 독립 비트로 둔다.
- `EditState::new(&str) -> Result<Self>`, `apply(&mut self, Edit) -> Result<()>`, `text(&self) -> &str`, `selection(&self) -> Range<usize>`, `cursor(&self) -> usize`, `marked(&self) -> Option<Range<usize>>`. 초기 커서는 끝이다. 임시 글을 포함한 한 줄 전체가 64 KiB까지다. 줄 구분자 U+2028·2029와 ⑧의 무해화 대상은 편집 단계에서 거부한다.
- Edit의 Mark(글, 상대 선택, 선택적 교체 범위)와 Insert(글, 선택적 교체 범위)는 명시한 범위, 현재 조합, 선택 순으로 대상을 정한다. 범위는 반열린 UTF-8 바이트다. 입력·결과 양쪽에서 문자소 경계를 확인한다. Mark는 새 글 시작에 상대 선택을 더하고 빈 조합은 표시를 푼다. Insert는 삽입 끝에 커서를 두고 조합을 푼다.
- Unmark는 글을 그대로 확정한다. Cancel은 첫 Mark 전 글과 선택을 되돌린다. Select·Left·Right·Backspace·Delete는 확정 뒤 문자소 단위로 움직인다. 선택이 있으면 삭제는 선택부터 지운다. Shift 이동은 기준점을 유지한다. Extend(위치)는 기준점을 두고 커서만 그 위치로 옮긴다.
- Move(Motion, Shift 여부)·DeleteTo(Motion)·SelectAll은 낱말·줄·글 단위 명령이다. Motion은 WordLeft·WordRight·LineStart·LineEnd·TextStart·TextEnd이고 한 줄에서는 줄과 글의 끝이 같다. 고른 글이 있으면 DeleteTo는 그것을 지운다. `word_edge(&str, usize, forward: bool) -> Option<usize>`는 문자나 숫자가 든 낱말의 끝(앞으로)이나 처음(뒤로)을 찾는다.
- `EditState::view(String, anchor: usize, cursor: usize, Option<Range<usize>>) -> Result<Self>`는 여러 줄 편집기가 입력기에 줄 한 줄 사본을 만든다. 위치가 글자 경계가 아니면 Invalid이고 빈 조합은 없는 것으로 본다.
- 경계: Key는 숨은 문자를 거부하는 Char와 13개 Named(Enter·Escape·Tab·Backspace·Delete·화살표 넷·Home·End·PageUp·PageDown)로 나누고 뗌의 반복을 거부한다. Pointer는 Down·Drag·Up에 버튼(Down은 클릭 수 1 이상), Move·Cancel에 버튼 없음·클릭 수 0을 요구하고 Wheel은 비유한 델타를 거부한다. 비조합 중 Unmark·Cancel은 변화 없이 성공하고, 선택 중 일반 좌우 이동은 끝으로 접히며, 삭제 뒤 인접 문자소가 합쳐져 커서가 경계 밖이면 상태를 보존한 채 Invalid다.
- 완료 조건은 `ㅎ → 하 → 한` 갱신 뒤 확정이 한 글자, 선택 교체 후 취소가 원문, 빈 조합 뒤 marked가 None인 것이다. NFD·ZWJ·결합 문자 삭제, 잘못된 상대 선택·초과 시 상태 불변을 시험한다. 무작위 편집 뒤 모든 범위가 유효한지 퍼즈한다.

## ⑮ 테마·대비

`Theme::new(Mode) -> Theme`, `color(&self, Role) -> Rgba`, `shade(&self) -> Rgba`, `contrast(Rgba, Rgba) -> f64`. Mode는 Light·Dark다. 라이트 배경과 다크 본문색은 새로 정했다. 아래 값은 불투명 sRGB다. `shade`는 위에 띄운 창의 뒤를 덮는 검은색이고 라이트 25%, 다크 60%다.

| 역할 | 라이트 | 다크 |
|---|---|---|
| 바탕 | #FFFFFF | #0B0B0B |
| 패널 | #F5F5F5 | #242424 |
| 도구·상태 막대 | #EEEEEE | #262626 |
| 트랙·장식선 | #DDDDDD | #303030 |
| 선택 배경 | #DBEAFE | #363636 |
| 본문·선택 글 | #0B0B0B | #F5F5F5 |
| 보조 글 | #474747 | #9C9C9C |
| 초점·필수 경계 | #0F4A96 | #519CED |
| 키 배경·글 | #474747·#FFFFFF | #9C9C9C·#0B0B0B |
| 경고·위험 원색 | #FBB315·#DC3C3D | #FBB315·#DC3C3D |
| 공급자 1·2·3 | #E76624·#338CED·#00A888 | #E76624·#338CED·#00A888 |

- 원본 TRACK #2A2A2A와 AXIS #474747은 다크 장식용으로도 쓴다. HEAT 순서는 #242424·#0F4A96·#1B64BE·#257DE0·#519CED·#9DC8F7이다. M2에 열지도는 없다.
- 채널을 255로 나눈 c가 0.04045 이하면 c/12.92, 그 밖은 ((c+0.055)/1.055)의 2.4승이다. 선형 RGB에 0.2126·0.7152·0.0722를 곱해 더한 밝기 L로 (밝은 L+0.05)/(어두운 L+0.05)를 구한다.
- 글은 4.5:1, 초점·필수 경계·식별 기호는 3:1 이상이다. 선택 행은 본문색만 쓴다. 공급자 색은 바탕 위 구분 기호에만 쓴다. 상태는 본문색 기호와 상태명을 함께 쓰고 경고·위험 원색은 장식에만 쓴다.
- 노트의 링크는 바탕·패널·트랙 위의 초점색 글이고, 낱말 속 코드는 트랙 위의 글이며, 숨은 문자 표시는 키 배경 위의 키 글이다. 모두 글의 기준인 4.5:1을 지킨다.
- 경계: Role은 표의 순서대로 Background·Panel·Bar·Track·Selection·Text·Muted·Focus·KeyBackground·KeyText·Warning·Danger·Provider1~3이다(본문·선택 글은 Text 하나, 키 배경·글은 둘로 나눈다). contrast는 불투명색을 전제하고 알파를 보지 않는다. 라이트의 공급자 3은 바탕에서만 3:1을 넘으므로(패널 위 약 2.77) 공급자 기호를 패널·막대·선택 행 위에 두지 않는다. HEAT 순서는 쓰는 기능이 생길 때 만든다.
- 완료 조건은 두 외관의 모든 사용 쌍을 반올림 없이 검사하고 다크 선택 행에 보조색을 쓰면 실패하는 것이다. 흑백에서도 상태명이 남는다.

## ⑯ 고정·쌓기·나눔·여백

- `layout(root: &Node, bounds: Rect) -> Result<Vec<(Id, Rect)>>`. Leaf·Fixed·Stack(행/열, 간격)·Split(축, 첫 폭, 막대 폭)·Padding(상우하좌)을 부모 우선 순서로 배치한다. 깊이 64, 노드 100,000개까지다.
- 결과는 Id가 있는 노드만 부모 우선·선언 순서로 담는다. Leaf는 자기 영역, Stack은 전체 영역, Split은 막대 영역이다. Fixed와 Padding은 자리만 정한다.
- 축은 Row(왼쪽부터)와 Column(위부터)이다. Stack은 간격 합을 먼저 빼고 직계 Fixed에 선언 순서로 남은 길이까지 준다. 나머지를 유동 자식 수로 나눠 1pt 단위로 내리고 마지막 유동 자식이 잔차를 받는다. 직각 방향은 전체 길이다.
- 간격 합이 전체를 넘으면 자식 길이는 모두 0이다. Split은 막대, 첫째, 둘째 순으로 남은 길이까지 배정한다. 여백은 왼쪽·위부터 빼며 각 축은 0에서 멈춘다. 빈 영역의 시작점까지 bounds 안으로 제한한다.
- 뿌리 깊이는 1이고 Fixed·Padding도 센다. 깊이·개수 초과는 Limit, 음수·비유한 길이, 중복 Id, Stack의 직계 자식이 아닌 Fixed는 Invalid다.

```rust
pub enum Axis { Row, Column }
pub enum Node {
    Leaf(Id),
    Fixed { length: f64, child: Box<Node> },
    Stack { id: Id, axis: Axis, gap: f64, children: Vec<Node> },
    Split { id: Id, axis: Axis, first: f64, bar: f64, children: Box<[Node; 2]> },
    Padding { top: f64, right: f64, bottom: f64, left: f64, child: Box<Node> },
}
```

- 완료 조건은 101pt에서 간격 1과 고정 40을 빼면 나머지 60, 과대 여백은 빈 영역, 깊이 65와 중복 Id는 오류인 것이다.

## ⑰ 적중·초점 이동

- `Targets::new(&[Target]) -> Result<Self>`, `hit(&self, Point) -> Option<Id>`, `step(&self, Option<Id>, reverse: bool) -> Option<Id>`. Target은 Id·영역·누적 클립·활성·초점 가능 여부를 가진다. 100,000개까지다.
- 그리기의 역순으로 클립 안에서 첫 활성 대상을 찾는다. Tab·Shift Tab은 배치 순·역순으로 순환한다. 모달은 자체 목록만 쓴다. 끌기는 누른 대상이 Up·Cancel·초점 상실까지 받는다.
- Target의 필드는 `id`·`area`·`clip`·`enabled`·`focusable`다. 목록은 배치 순서이고 뒤에 있을수록 위에 그린다. 중복 Id는 Invalid, 개수 초과는 Limit다.
- `step`은 활성이고 초점을 받을 수 있으며 폭과 높이가 0보다 큰 대상만 돈다. 지금 대상이 없거나 목록에 없으면 처음(역순이면 마지막)부터 찾는다. 클립에 가려진 대상은 건너뛰지 않는다. 초점을 받은 쪽이 보이게 스크롤한다.
- `Capture::route(&mut self, &Targets, &Event) -> Option<Id>`가 포인터 사건을 받을 대상을 정한다. 누른 대상이 같은 버튼을 놓을 때까지 이동·끌기·다른 버튼을 받고, 놓기·Cancel·초점 상실을 마지막으로 받으면 포획을 푼다. 같은 버튼을 다시 누르면 앞의 놓기를 놓친 것으로 보고 새로 찾는다. 빈 곳을 누른 끌기는 아무도 받지 않는다. 새 목록에 없는 대상의 포획은 푼다. 휠은 포획과 관계없이 포인터 아래 대상이 받는다. 키·편집·명령 사건은 다루지 않는다.
- 완료 조건은 겹친 두 대상의 위쪽 우선, 가려진 부분 제외, 비활성 건너뛰기, 빈 목록 None, 영역 밖에서 놓은 뒤 포획 해제다.

## ⑱ 글자·단추

- `Label::new(&str, Font) -> Result<Self>`, `Label::with_tail(text: &str, tail: &str, Font) -> Result<Self>`(자를 때도 `tail`을 남긴다), `Label::draw(&self, area: Rect, centered: bool, color: Rgba, &dyn Measure, &mut Builder) -> Result<()>`, `Button::new(Id, Label, enabled: bool) -> Self`. 글은 ⑧을 거쳐 영역에 클립한다. 본문과 `tail`을 더한 것이나 `tail`에 `…`를 더한 것이 글 하나의 한도를 넘으면 Limit이다. 단추는 기본·눌림·초점·비활성을 구분한다.
- 완료 조건은 같은 단추 안에서 누르고 놓기 또는 Enter·Space 한 번에 활성화 한 번, 반복 키·밖에서 놓기·비활성은 0회다. 네 상태의 글·초점선 스냅숏을 비교한다. 긴 이름의 단추에서도 `tail`과 양쪽 여백이 남는다.
- 글은 세로 가운데에 놓고 기준선을 1pt 단위로 맞춘다. Label은 왼쪽부터, 단추는 가운데에 쓴다. 영역보다 길면 왼쪽부터 들어가는 만큼 쓰고 끝에 `…`를 붙인다. `with_tail`로 만든 것은 `…` 뒤에 `tail`을 그대로 붙여, 고르는 단추의 ‘▾’가 긴 이름에 밀려 사라지지 않게 한다. `…`도 들어가지 않는 폭이면 자르기만 한다. 단추의 글은 양쪽 끝에서 4pt를 비운다. 단추는 반지름 6pt이고 테두리는 1pt 트랙, 초점일 때 2pt 초점색이다. 바닥은 패널, 눌린 동안 포인터가 안에 있을 때만 선택 배경이다. 비활성 글은 보조색이다. `Button::draw(area, dim, …)`는 `dim`이면 활성인 단추도 비활성처럼 흐리게 그린다. 눌러서 까닭을 들을 수 있어야 하는 단추에 쓴다.
- 경계: 왼쪽 버튼만 받는다. 누른 채 밖으로 나갔다가 돌아와 놓으면 활성화한다. Cancel과 초점 상실은 누름을 푼다. Enter·Space는 수정 키가 없을 때만 받는다. 비활성 단추는 초점도 받지 않는다.

## ⑲ 스크롤

- `Scroll::new(content: Size, viewport: Size) -> Self`, `move_by(&mut self, dx: f64, dy: f64) -> Result<Point>`, `rows(&self, height: f64, count: usize) -> Result<Range<usize>>`. 양의 행 높이와 최대 100,000행이다.
- 두 축은 0부터 콘텐츠와 창 차이의 양수 부분까지다. 크기 변경 때 다시 제한한다. 부분 행을 포함한 보이는 행만 그린다.
- 정밀 델타는 pt 그대로, 일반 휠은 행 높이를 곱해 위치에서 뺀다. 완료 조건은 20pt 행, 높이 40, 위치 5에서 0..3, 끝에서 추가 이동 없음, 축소 뒤 위치 복귀, 관성 종료 뒤 인공 이동 0회다.
- `position(&self) -> Point`, `resize(&mut self, content: Size, viewport: Size) -> Result<Point>`, `wheel(&mut self, &WheelEvent, row_height: f64) -> Result<Point>`. 위치를 바꾸는 함수는 모두 새 위치를 돌려준다.
- `paint(&self, Rect, &Theme, &mut Builder) -> Result<()>`는 콘텐츠가 창보다 큰 축에만 오른쪽·아래 끝에 위치 막대를 그린다. 두께 4pt, 가장자리에서 2pt, 길이는 보이는 비율대로이고 24pt보다 짧아지지 않는다. 색은 75%의 보조색이라 바탕·패널·트랙·선택 배경 위에서 모두 3:1 이상이다. 누르거나 끌 수 없다. 목록·행렬·노트가 함께 쓴다. `bar_room(&self) -> f64`는 세로 막대가 보일 때 막대와 양쪽 여백의 폭 8pt, 아니면 0이다. 목록의 행은 그만큼 좁아져 글과 선택 배경이 막대 밑에 깔리지 않는다.
- 경계: 비유한 이동량과 0 이하·비유한 행 높이는 Invalid, 100,000행 초과는 Limit이고 위치는 그대로다. 창 높이가 0이면 보이는 행이 없다. 관성은 운영체제가 보낸 휠 사건만 따르고 스스로 만들지 않는다.

## ⑳ 목록·트리

- `Tree::new(&[Row]) -> Result<Self>`, `toggle(&mut self, Id) -> Result<()>`, `selected(&self) -> Option<Id>`, `is_open(&self, Id) -> Option<bool>`(자식이 없거나 없는 행이면 `None`). Row는 Id·깊이·제목·보조 글·활성이다. 깊이 0부터 전위 순서로 64단, 100,000행, 제목과 보조 글의 합 4 MiB까지다. 모두 깊이 0이면 목록이다.
- 위아래는 보이는 활성 행만 이동하고 오른쪽은 펼침·첫 자식, 왼쪽은 접기·부모 이동이다. 선택을 보이도록 스크롤한다.
- 완료 조건은 깊이 도약·중복 거부, 선택된 자손을 접으면 부모 선택, 빈 목록 이동 무효, 1만 행에서 가시 행만 Text 생성이다.
- Row의 필드는 `id`·`depth`·`title`·`detail`·`enabled`다. 처음에는 모두 펼치고 첫 활성 행을 고른다. 활성 행이 없으면 고른 행도 없다. 제목은 ⑧의 `visible`을 거친 길이로 센다.
- 행은 28pt(`Tree::ROW_HEIGHT`), 글은 시스템 13pt다. 들여쓰기는 단마다 16pt이고 폭의 절반에서 멈춘다. 자식이 있는 행은 제목 앞 20pt에 접힘 화살표를 선으로 그린다. 고른 행은 선택 배경이고 초점이 있으면 2pt 초점선을 두른다. 비활성 글은 보조색이다. 보조 글은 오른쪽 끝에 보조색으로, 고른 행에서는 본문색으로 쓴다. 폭의 절반까지 쓰고 제목은 그 앞에서 자른다.
- 활성 행을 누르면 고르고 같은 행에서 놓으면 활성화한다. 화살표를 누르면 고르지 않고 접거나 펼친다. Enter·Space는 고른 행을 한 번 활성화한다. 위아래는 끝에서 멈추고 반복 키를 받는다. 수정 키가 있으면 받지 않는다.
- `Tree::update(&mut self, &[Row], opens: impl Fn(Id) -> bool) -> Result<()>`는 행을 바꾸되 같은 Id의 펼침·선택·누름과 초점·스크롤을 유지한다. 자식이 새로 생긴 행은 `opens(id)`가 참이면 펼치고 아니면 접는다. 고른 행이 사라지거나 접힌 행 안에 들면 뒤쪽으로 가장 가까운 보이는 행을, 없으면 앞쪽 행을 고른다. 그런 행도 없으면 첫 활성 행이다. `show(&mut self, Id) -> Result<()>`는 조상을 펼치고 그 행을 고른다. 없는 행이나 비활성 행은 Invalid다.
- 경계: `toggle`은 자식이 있는 활성 행만 받고 그 밖은 Invalid다. 왼쪽 키의 부모는 가장 가까운 활성 조상이다. 접었다 펴도 안쪽의 접힘은 그대로다. 깊이 도약과 중복 Id는 Invalid, 단·행·제목 합 초과는 Limit다.
- `Scroll::key(&mut self, &KeyEvent, step: f64) -> Result<Point>`은 보조 키 없이 누른 위·아래 화살표로 `step`만큼, Page Up·Page Down·빈칸으로 창 높이에서 `step`을 뺀 만큼(적어도 `step`), Home·End로 끝까지 움직인다. 다른 키와 뗀 키는 그대로 둔다.
- `Scroll::reveal(&mut self, Rect) -> Result<Point>`은 영역이 보일 만큼만 움직이고, 영역이 창보다 크면 시작점에 맞춘다.

## ㉑ 탭

- `Tabs::put_first(&mut self, Id, &str) -> Result<()>`는 탭을 더하거나 제목을 고쳐 맨 앞에 두고 기존 선택을 유지한다.
- `Tabs::retitle(&mut self, Id, &str) -> Result<()>`은 있는 탭의 제목만 고친다. 없는 탭이면 아무것도 하지 않는다. `Tabs::has(&self, Id) -> bool`은 그 탭이 있는지 본다.
- `Tabs::new(&[(Id, String)]) -> Result<Self>`, `select(&mut self, Id) -> Result<()>`, `close(&mut self, Id) -> Result<Option<Id>>`. 256개, 제목당 256바이트다. 처음은 첫 탭, 빈 경우 None이다.
- 완료 조건은 좌우 순환과 클릭의 동일 선택, 선택 탭 닫기 뒤 오른쪽 우선·없으면 왼쪽, 마지막 닫기 뒤 빈 본문, 알 수 없는 Id 거부다.
- `selected(&self) -> Option<Id>`. `close`는 닫은 뒤 고른 탭을 돌려준다. 고르지 않은 탭을 닫으면 선택은 그대로다. `put(&mut self, Id, &str) -> Result<()>`는 그 Id의 제목을 바꾸고, 없으면 끝에 더한다. 고른 탭은 그대로다.
- 탭 폭은 영역을 탭 수로 나눈 값을 96~200pt로 제한하고 1pt 단위로 내린다. 넘치면 가로로 스크롤하고, 고른 탭이 바뀌면 그 탭이 보이게 움직인다. 휠로도 움직인다.
- 바닥은 막대색이고 고른 탭은 바탕색에 위쪽 2pt 초점색 표시와 본문색 글을 쓴다. 나머지 글은 보조색이다. 글은 좌우 8pt를 비우고 그 안에서 자른다. 초점이 있으면 고른 탭에 2pt 초점선을 두른다.
- 경계: 왼쪽 버튼을 누르는 순간 고른다. 방향키는 반복을 받고 수정 키가 있으면 받지 않는다. 중복·미지 Id는 Invalid, 개수·제목 초과는 Limit다.

## ㉒ 한 줄 입력 위젯

- `Field::new(Id, EditState) -> Self`, `with_hint(self, &str) -> Result<Self>`, `state(&self) -> &EditState`, `caret(&self, Rect, &dyn Measure) -> Result<Rect>`. ⑫를 공유하며 선택 배경·글·조합 밑줄·초점 커서 순으로 그린다. 긴 글은 가로로 이동해 커서를 노출하고 클릭은 이동량을 더해 hit에 넘긴다.
- `view(&self, Rect, &dyn Measure) -> Result<FieldView>`는 글꼴·글 영역·기준선·가로 이동량을 돌려준다. 입력기 사본이 이 값을 쓴다. `caret`은 폭 2pt, 높이는 글꼴의 위아래 길이다.
- `Field`는 Event::Edit·Pointer·Focus를 받고 글이 바뀌면 `Action::Edit`을 돌려준다. 왼쪽 버튼을 누르면 커서를 두고, 끌면 기준점을 두고 넓힌다. 초점이 바뀌면 조합을 확정한다. 좌우 8pt를 비우고, 테두리는 트랙색 1pt, 초점이 있으면 초점색 2pt다. 커서는 초점이 있고 선택이 없을 때만 그린다. 글이 비었으면 커서 자리에서 4pt 뒤에 안내 글을 보조색으로 보인다.
- 편집이 거부되거나 잴 수 없는 글이 되면 오류를 돌려주고 상태를 그대로 둔다. 호출자가 그 이유를 화면에 보인다.
- `single_line(&str) -> Result<String>`이 아래의 붙여넣기 변환을 한다.
- 붙여넣기는 원문 4 MiB까지 받는다. 끝의 CR·LF를 모두 지운 뒤 내부 CRLF 한 쌍, 단독 CR·LF, 탭을 각각 공백 하나로 바꾼다. 나머지 ⑫ 금지 문자나 교체 후 64 KiB 초과는 전체를 거부하고 화면에 이유를 보인다. 글·선택·조합은 유지한다.
- 완료 조건은 `가\r\n나\t다\n`이 ‘가 나 다’가 되고 NUL·U+202E가 섞이면 전체 거부되는 것, 한글 조합 밑줄의 두 끝과 확정 뒤 제거, Shift 선택·끌기, 좁은 칸의 끝 커서 클릭 왕복, 붙여넣기 초과 뒤 원문 유지 스냅숏이다.

## 줄바꿈

- `wrap(&[Span], max: f64, &dyn Measure, &mut Widths) -> Result<Vec<WrappedRow>>`. Span은 글과 글꼴이다. 행의 Piece는 Span 번호, 바이트 범위, 종류(Text·Tab·Mark), 가로 위치, 폭이다. 줄바꿈 문자는 어느 조각에도 넣지 않는다.
- 한글과 라틴 낱말은 통째로 다음 행에 보내고, 한자와 가나는 글자 사이에서 나눈다. 닫는 괄호와 문장부호로 행을 시작하지 않고 여는 괄호로 끝내지 않는다. 낱말 뒤의 공백은 폭을 넘어도 그 행에 남는다.
- 폭보다 긴 낱말과 256바이트를 넘는 낱말은 문자소 사이에서 자른다. 탭은 공백 네 칸 간격의 다음 자리까지다. 숨은 문자와 256바이트를 넘는 문자소는 Mark이고 `mark_label(&str) -> Result<String>`이 `<U+XXXX>`나 `<N bytes>`를 만든다. 행 하나는 4,096바이트까지다.
- `Widths`는 잰 낱말의 폭을 글꼴마다 65,536개까지 기억하고 넘으면 비운다.
- 완료 조건은 무작위 글에서 줄바꿈을 뺀 모든 바이트가 순서대로 한 번씩 나오고, 조각의 위치가 앞 조각의 끝이며, 조각이 둘 이상인 행이 공백을 빼면 폭을 넘지 않는 것이다. 폭보다 넓은 Mark는 예외다.

## ㉓ 나눔 막대·접기

- `Divider::new(Id, width: f64, min: f64, max: f64) -> Result<Self>`, `resize(&mut self, delta: f64) -> Result<f64>`, `toggle(&mut self) -> f64`. 펼친 너비를 기억한다. 범위 역전은 Invalid다. `kept(&self) -> (f64, bool)`은 펼친 너비와 접힘을 주고, `restore(&mut self, width: f64, closed: bool) -> Result<f64>`가 되돌린다. 너비는 범위로 잘라 쓰며, 음수와 유한하지 않은 값은 Invalid이고 아무것도 바꾸지 않는다.
- 완료 조건은 드래그와 방향키 8pt 이동의 동일 결과, 양 끝 제한, 접으면 0, 다시 열면 직전 폭, 축소 후 새 상한 준수다.
- `width(&self) -> f64`는 보이는 폭이고 접으면 0이다. `limit(&mut self, min: f64, max: f64) -> Result<f64>`는 범위를 바꾼다. 범위가 줄면 보이는 폭만 줄이고, 다시 늘면 사용자가 정한 폭까지 돌아온다. 줄어든 채로 끌거나 키로 옮기면 그 폭이 새로 정한 폭이다.
- `before_right_panel(self) -> Self`는 오른쪽 패널의 왼쪽 경계다. 경계를 오른쪽으로 옮기면 폭이 준다.
- 끌기는 누른 점에서 움직인 거리로 폭을 구해, 끝을 넘은 포인터가 돌아와야 다시 움직인다. 왼쪽·오른쪽 키는 8pt씩 옮기고 반복을 받는다. Enter는 반복이 아닐 때 접거나 편다. 폭이 바뀌면 새 폭을 Action으로 돌려준다.
- 막대는 트랙색이고 초점이 있거나 끄는 동안 초점색이다. 접힌 막대는 끌거나 방향키로 움직이지 않는다.
- 경계: 음수·비유한 값과 범위 역전은 Invalid이고 상태는 그대로다. 처음 폭이 범위 밖이면 가까운 끝으로 맞춘다. 누른 자리가 막대 안인지는 적중에서 정한다.

## ㉗ 명령 팔레트

- ㉒의 입력 칸과 ⑳의 목록을 겹쳐 쓴다. 이름을 찾고 순서를 정하는 일은 `kestrel-search.md`의 `rank`가, 화면에 잇는 일은 `app.md` ㉗이 한다.

## ㉙ 노드·행렬

- `Flow::update(&mut self, &[FlowNode], &[FlowLink]) -> Result<()>`는 노드와 관계를 바꾼다. 같은 Id로 옮겨 둔 카드의 자리와 선택·끌기, 화면과 행렬의 이동량·초점을 유지한다. 옮기지 않은 카드는 바뀐 관계에 맞춰 다시 놓는다. 고른 노드가 사라지면 선택을 푼다.
- 카드를 두 번 누르거나 노드를 고르고 Enter를 누르면 `Action::Activate(id)`를 보낸다.
- `Flow::new(&[FlowNode], &[FlowLink], corner: &str, total: &str) -> Result<Self>`, `pick(&mut self, Option<Pick>) -> Result<()>`, `picked(&self) -> Option<Pick>`. FlowNode는 Id·열·제목·종류·상태·끝줄·색, FlowLink는 보낸 쪽·받은 쪽·종류·횟수·색과 마지막 기록의 차례(`last`, 클수록 나중)다. Pick은 노드 하나 또는 보낸 쪽과 받은 쪽의 쌍이다.
- 위는 노드 화면, 아래는 보낸 쪽을 행으로 받은 쪽을 열로 둔 행렬이다. 두 곳은 고른 것을 함께 쓴다. 행렬 높이는 (노드 수 + 2) × 24pt이고 영역의 절반까지이며 넘치면 스크롤한다. 한쪽 막대 때문에 다른 쪽도 필요한지 살펴 세로 막대의 폭과 가로 막대의 높이를 여백까지 각각 8pt씩 뺀다. 남은 영역을 칸과 머리글·이름의 표시, 스크롤 한계와 누른 자리 판정에 함께 쓴다.
- 카드 폭은 168pt, 열 간격은 64pt, 카드 간격은 20pt다. 가장 높은 열(같으면 앞의 열)을 먼저 쌓고, 가까운 열부터 카드마다 이미 놓은 카드 가운데 이어진 것들의 가운데에 맞춘다. 순서는 바꾸지 않고 겹치면 아래로 민다. 이어진 것이 없으면 바로 위 카드 아래에 둔다. 포트는 연결선에서 만들며 같은 쪽·방향·종류는 하나로 모은다. 나가는 포트는 채운 점, 들어오는 포트는 빈 점이다.
- 연결선은 뒤 열로 가면 오른쪽에서 왼쪽으로, 앞 열로 가면 왼쪽에서 오른쪽으로, 같은 열이면 오른쪽끼리 잇는다. 삼차 곡선을 선분 16개로 그리고 받는 쪽에 화살촉을 둔다. 횟수는 선을 모두 그린 뒤에, 포트에 모인 선이 적은 쪽 끝 가까이에 그린다. 카드나 먼저 그린 횟수와 겹치면 같은 선 위의 다른 자리로 옮기고, 비어 있는 자리가 없으면 쓰지 않는다. 카드를 고르면 이어진 선의 횟수만 놓으므로 자리가 늘어난다. 그래도 놓지 못한 횟수는 행렬의 합계에 들어 있다.
- 고른 것과 관계있는 선만 굵게 하고 나머지는 흐리게 하며 횟수를 뺀다. 칸에는 횟수와 종류를 두 개까지 쓰고 더 있으면 ‘…’를 붙인다. 마지막 기록이 실패면 뒤에 ‘실패’를 적어 색이 없어도 알 수 있다. 한 칸에 종류가 여럿이면 점의 색은 차례가 가장 나중인 것을 따르고, 글은 항상 글자색이다. 칸의 바닥은 트랙색이고, 고른 것과 관계있는 칸만 선택 배경에 초점색 테두리를 두른다. 이름은 노드를 고르면 그 행과 열을, 칸을 고르면 보낸 쪽의 행과 받은 쪽의 열만 초점색으로 쓴다. 끝 행과 끝 열은 합계다. 색에는 항상 글이 따른다.
- 카드를 끌면 그 카드만, 빈 곳을 끌거나 휠을 굴리면 화면 전체가 움직인다. 카드·행 제목·열 제목을 누르면 노드를, 연결선(6pt 안)과 칸을 누르면 쌍을 고른다. 빈 곳을 누르거나 Esc를 누르면 놓는다. 방향키는 이웃 카드를 고르고 Option을 함께 누르면 고른 카드를 8pt 옮긴다.
- 처음에는 전체를 가운데에 둔다. 다 들어가지 않는 방향은 맨 위(왼쪽)부터 보이고, 첫 카드가 온전히 보일 만큼만 옮긴다. 가장자리에서 16pt를 비우고, 카드가 겨우 들어가는 폭이면 남는 만큼만 비운다. 키나 `pick`으로 고른 카드는 보이게 옮긴다. 화면을 어디로 끌어도 카드 묶음의 48pt는 남는다.
- 경계: 노드 800개, 연결선 2,000개, 열 64개, 글 256바이트까지다. 중복 노드, 모르는 노드나 자기 자신으로 가는 선, 같은 쌍과 종류의 반복은 Invalid, 초과는 Limit이다. 한도까지 채워도 8,192×8,192pt까지는 표시 목록 한도 안이다.
- 완료 조건은 경계 거부, 행렬 합계와 연결선 횟수의 일치, 이어진 카드가 나란히 놓이는 것, 포트를 함께 쓰거나 엇갈린 선의 횟수가 겹치지 않는 것, 화면보다 큰 묶음이 맨 위에서 열리고 첫 카드가 온전한 것, 칸의 색이 마지막 기록을 따르는 것, 어디까지 굴려도 온전히 보이는 칸의 글을 위치 막대가 가리지 않는 것, 카드·행·열과 선·칸에서 고른 결과의 일치, 끌기에서 다른 카드가 움직이지 않는 것, 먼 휠과 끌기 뒤에도 카드가 남는 것, 가장 긴 열의 끝 카드도 8pt씩 움직이는 것, 0×0부터 8,192×8,192pt까지 모든 크기에서 그리기 성공이다.

## 접근성 트리 (`ax`)

- `ax` 모듈은 플랫폼을 모르는 접근성 트리다. macOS에 보이는 일은 `kestrel-macos.md` ㉖이 한다.
- `Role`은 `Window`·`Toolbar`·`Group`·`Button`·`Tabs`·`Tab`·`List`·`Row`·`Text`·`Heading(u8)`·`Link`·`Check`·`Field`·`Editor`·`Image`·`Table`·`Cell`·`Splitter`다. `Heading`은 1~6단계만 받는다.
- `Key { area: Id, item: u64 }`는 화면 영역(`item = 0`)과 그 안의 항목을 구분한다. `State`는 `enabled`·`focused`·`selected`·`guarded`·`modal`과 `open`·`checked`·`level`·`place`(1부터 센 `(차례, 전체)`)를 담는다. `Written { text, selected }`는 `Field`·`Editor`의 UTF-8 글과 바이트 선택 범위다.
- `Tree::new(Node) -> Result<Tree>`는 중복 `Key`, 잘못된 제목 단계·`place`·문자 경계 밖 선택을 `Invalid`로, 노드 2,000개·깊이 16·글 합계 1 MiB·이름 4 KiB 초과를 `Limit`로 거부한다.
- `Tree::find(Key)`는 그 열쇠의 노드를, `Tree::hit(Point)`는 그 점을 담은 가장 깊은 노드(나중 형제 우선)를, `Tree::focused()`는 초점이 있는 가장 깊은 노드를 돌려준다. `Tree::snapshot() -> String`은 들여쓰기 한 줄에 노드 하나씩 역할·이름·값·글·상태·자리를 결정적으로 적는다.
- `Action`은 `Press`·`Focus`·`Open(bool)`·`Show`다. `Tree::ax_rows`·`Tabs::ax_tabs`·`Flow::ax_children`은 보이는 범위와 앞뒤 32개(흐름은 최대 256개)만 노드로 만들고 `place`에 전체 수를 담는다.
