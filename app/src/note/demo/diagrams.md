# 별빛 정원

## 물 주기

~~~mermaid
flowchart LR
 A[흙 확인] --> B{말랐나요?}
 B -->|예| C[물 주기]
 B -->|아니요| D[내일 확인]
 C --> D
~~~

## 관측 기록

~~~mermaid
sequenceDiagram
 정원사->>온실: 오늘의 온도
 온실-->>정원사: 21도
 정원사->>수첩: 새싹 세 개
~~~

## 씨앗 상자

~~~mermaid
mindmap
 씨앗
   꽃
     달맞이꽃
     제비꽃
   허브
     박하
     바질
~~~

## 봄 일정

~~~mermaid
timeline
 3월 : 흙 고르기
 4월 : 씨 뿌리기
 5월 : 모종 옮기기
~~~
