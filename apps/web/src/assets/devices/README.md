# 제품 사진

사이드바 목록과 장치 헤더에 쓰는 제품 사진입니다. 원본의 배경을 투명하게 하고 여백을 잘라 정사각형 320px WebP로 만들었습니다.

- **위치가 곧 모델 id입니다.** `<brand>/<model>.webp`는 모델 id `<brand>.<model>`의 사진입니다 (예: `ibasso/dc-tonfa.webp` → `ibasso.dc-tonfa`).
  지원하지 않는 모델(`UNSUPPORTED`)도 같은 규칙입니다 (예: `fiio/qx11-game.webp` → `fiio.qx11-game`).
  [`../../devices.ts`](../../devices.ts)가 `import.meta.glob`으로 모두 읽으므로 사진을 넣을 때 코드를 고치지 않습니다. 사진이 없는 모델은 목록에 중립적인 상자 그림이 나옵니다.
- **원본 고르기:** 제조사의 공식 제품 페이지나 이미지 CDN, 그다음 공식 웹앱이 쓰는 장치 그림을 씁니다. 같은 모델에 둘 다 있으면 제품이 더 크게 담긴 쪽을 고릅니다.
  제조사 사이트가 자동 요청을 막으면 그 페이지의 Wayback Machine 사본에 남은 공식 이미지를 씁니다. 원본 파일은 저장소에 넣지 않습니다.
- **원본 주소**는 제조사 폴더의 `README.md` 표에 적습니다: [iBasso](ibasso/README.md), [NiceHCK](nicehck/README.md), [FiiO](fiio/README.md), [TOPPING](topping/README.md), [JCally](jcally/README.md), [TANCHJIM](tanchjim/README.md), [MOONDROP](moondrop/README.md), [Fosi Audio](fosi/README.md), [SHANLING](shanling/README.md).
