# Poplar Watch

[English](README.md) | 한국어

윈도우 바탕화면에 놓고 쓰는 작은 CPU, RAM, 네트워크 모니터입니다.\
CPU가 바빠질수록 비버가 나뭇가지를 빨리 갉아 먹고, 한가해지면 웅크리고 잡니다.

![Poplar Watch: CPU가 바쁠 때 가지를 먹다가 한가해지면 잠드는 비버](docs/demo.gif)

## 보여주는 것

- **CPU**: 현재 사용률과 최근 60회 측정값 그래프
- **RAM**: 사용률(%), 사용량 / 전체(GB), 막대
- **NET**: 다운로드와 업로드 속도

위젯은 바탕화면에 바로 그려지고 다른 창들 뒤에 있습니다.\
클릭은 그대로 통과하므로 작업을 방해하지 않습니다.\
작업 표시줄에 버튼도 생기지 않습니다.

트레이 아이콘도 같은 비버라서, 창에 가려 바탕화면이 안 보일 때도 볼 수 있습니다.\
마우스를 올리면 CPU와 RAM 사용률이 나옵니다.

## 비버

- CPU가 바쁠수록 빨리 씹습니다. 사용률 60%에서 가장 빨라집니다.
- 먹을수록 가지가 짧아지고, 다 먹으면 새 가지를 집어 듭니다.
- CPU 사용률이 몇 초 동안 10% 아래로 유지되면 졸다가 누워서 잡니다.
- 15%가 되면 깹니다.

## 설치

1. [Releases](https://github.com/dwbeaver/poplar-watch/releases) 페이지에서 `PoplarWatch.exe`를 받습니다.
2. 아무 폴더에나 두고 실행합니다. 설치 프로그램은 없습니다.

64비트 Windows 10 또는 11에서 동작합니다.

처음 실행할 때 **Windows의 PC 보호** 라는 파란 화면이 뜰 수 있습니다.\
파일에 코드 서명이 없어서 뜨는 경고입니다.\
**추가 정보**를 누른 뒤 **실행**을 누르면 됩니다.

받은 파일을 믿기 어렵다면 [직접 빌드](#소스에서-빌드)할 수 있습니다.

## 설정

알림 영역(트레이)의 비버 아이콘을 우클릭합니다.

| 메뉴 | 하는 일 |
| --- | --- |
| **Position** | 위젯을 화면의 어느 구석에 둘지 |
| **Update every** | 수치를 갱신하는 간격: 1초, 2초, 5초 |
| **Color** | White, Black, Brown, Yellow, Beige, Cream, Dark brown |
| **Start with Windows** | 로그인할 때 Poplar Watch를 자동으로 시작 |
| **Exit** | 종료 |

고르면 바로 적용되고 기억됩니다.\
선택은 `PoplarWatch.exe` 옆의 `config.toml`에 저장됩니다.

화면 가장자리에서 띄우는 거리처럼 메뉴에 없는 값은 이 파일을 직접 고쳐서 바꿀 수 있습니다.\
전체 항목은 [config.example.toml](config.example.toml)에 있습니다.

## 제거

**Start with Windows**를 끄고 **Exit**를 누른 뒤 `PoplarWatch.exe`와 `config.toml`을 지우면 됩니다.\
그 밖에 PC에 남는 것은 없습니다.

## 소스에서 빌드

[Rust](https://www.rust-lang.org/tools/install)(stable)가 필요합니다.

```
cargo build --release
```

결과물은 `target\release\PoplarWatch.exe`입니다.

## 그림

비버와 앱 아이콘은 AI 이미지 도구(ChatGPT, Codex)로 만들었습니다.

## 라이선스

[MIT](LICENSE)
