# 0001: 核の言語と、各環境への接続の方法

- 状態: 承認
- 日付: 2026-12-31
- ゲート: G1
- 関連: spec 1.3, spec 4.2, spec 4.14, spec 7.1, spec 7.5, spec 8

## 背景
一つの核を、Unity・Godot・Web と Node.js・Unreal や自作エンジン（C/C++）のすべてから使えるようにする（spec 8）。
最初の版で接続部品を作り、動作を保証するのは Web・Node.js と Unity である（spec 1.3）。
選定に強く効く要件は次のとおり。

- 環境ごとに核を書き直さない。特定のエンジンに依存しない
- 拡張のコードを、組み込み先の言語で書ける（spec 4.14）
- 整数だけの計算と自前の乱数で、環境によらず同じ結果になる（spec 4.2）
- 組み込み先に、追加の実行環境をなるべく求めない
- 壊れた入力でも停止しない（spec 7.4）
- Linux のコマンドラインで自動テストを実行し、JUnit XML を出力できる

オーナーから聞いた前提:
- 人間の動作確認は Windows の PC で行う
- Unity は 6.7 LTS で確認できる。これを対応する最低の版とする
- 処理時間（spec 7.1）を測る基準の PC は、開発用の Linux PC（Ryzen 9 8945HS）とする

## 候補
| 観点 | A: Rust | B: C# (.NET) | C: C++ |
|------|---------|--------------|--------|
| Web・Node.js への接続 | ◎ WebAssembly に変換し、JavaScript から呼ぶ。実行環境は含まない | △ .NET の実行環境ごと配るため大きい。小さくする方法（NativeAOT-LLVM）は正式な機能ではない | ○ Emscripten で WebAssembly に変換する |
| Unity への接続 | ○ OS ごとのネイティブの部品を C# から呼ぶ。OS ごとにビルドが必要 | ◎ C# のコードをそのまま使える | ○ A と同じ |
| Godot への接続（後の版） | ○ ネイティブの拡張として作れ、GDScript からも使える | △ .NET 版の Godot が必要 | ○ A と同じ |
| Unreal・C/C++ への接続（後の版） | ○ C 形式の呼び出し口を使う | △ NativeAOT で部品にはできるが、組み込みの例が少ない | ◎ そのまま使える |
| 拡張のコードを組み込み先の言語で書く | ○ 関数を渡して呼び返す | Unity は◎、Web と C++ は△ | ○ A と同じ |
| 壊れた入力への強さ | ◎ メモリの誤りをコンパイル時に防ぐ。処理しない失敗も見つけやすい | ◎ メモリの誤りは起きない | △ 誤りがあると異常終了や脆弱性になる。検査の道具で補う必要がある |
| 環境によらず同じ結果 | ◎ 整数の桁あふれの扱いを明示できる | ○ | △ 符号付き整数の桁あふれが未定義の動作になる |
| Claude が自律で扱いやすいか | ◎ すべてテキストと CLI。開発 PC に導入済み | ○ CLI で扱える。開発 PC に SDK の導入が必要 | ○ CLI で扱える。CMake と Emscripten の導入が必要 |
| 自動テストのしやすさ | ◎ cargo-nextest が JUnit XML を出力する | ◎ 標準のテストの仕組みで出力できる | ○ テスト用のライブラリが必要 |
| ライセンス・費用 | MIT / Apache-2.0。無料 | MIT。無料 | コンパイラは無料。ライブラリは個別に確認 |
| Windows でのビルド | ○ rustup と、Visual Studio の C++ ビルドツール（数 GB）を導入する | ◎ .NET SDK だけ | △ C++ ビルドツールと CMake に加え、依存の管理が必要 |
| 配布のしやすさ | ○ OS ごとの部品を作って同梱する | Unity は◎、Web は△ | ○ A と同じ |
| 利用者が核を直したいときの学習コスト | △ 習得に時間がかかる。使うだけなら不要 | ◎ Unity の開発者になじみがある | ○ |

TypeScript の核も検討したが、Unity と C/C++ で JavaScript の実行環境が必要になり、spec 8 の希望に合わないため除いた。

## 推奨
A の Rust を推奨する。
4 環境のすべてに、追加の実行環境なしで同じ核を届けられるのは A と C で、そのうち壊れた入力と再現性に強いのが A である。
B は Unity だけなら最良だが、同じく最初に保証する Web・Node.js への接続が最も弱い。

### 構成
| 場所 | 内容 |
|------|------|
| `crates/core` | 核。ファイル・通信・画面を使わない |
| `crates/cli` | 対戦ツール |
| `crates/ffi` | C 形式の呼び出し口。Unity が使い、後の版で Godot・C/C++ も使う |
| `crates/wasm` | WebAssembly の呼び出し口 |
| `packages/web` | Web・Node.js 用の接続部品（TypeScript）と組み込み例 |
| `packages/unity` | Unity 用の接続部品（C#）と組み込み例 |
| `rules/` | 見本ルールとカードの定義（JSON） |
| `params/params.json` | 仕様書のパラメータの値。ビルドのときに核に取り込む |
| `tests/acceptance/` | 受け入れテスト |

- 接続部品と核の間では、行動・状態・出来事を JSON の文字列で受け渡す。呼び出し口の数を少なくし、環境ごとの差を減らすため
- AI の思考は核の中で行うため、JSON の変換が何度も起きることはない
- C 形式の呼び出し口では、核の失敗をエラーに変えて返し、組み込み先のプログラムを停止させない

### 使うライブラリと道具
版は 2026-12-30 に crates.io と npm で確認した。

| 名前 | 版 | ライセンス | 用途 | 製品に含まれるか |
|------|----|------------|------|------------------|
| Rust | 1.98.0（固定） | MIT / Apache-2.0 | 核・対戦ツール | - |
| serde / serde_json | 1.0 系 | MIT / Apache-2.0 | JSON の読み書き | 含む |
| wasm-bindgen | 0.2 系 | MIT / Apache-2.0 | WebAssembly の呼び出し口 | Web のみ |
| unicode-width | 0.2 系 | MIT / Apache-2.0 | 文字の表示幅（spec 7.1） | 対戦ツールのみ |
| Newtonsoft Json（Unity 公式パッケージ） | Unity 6.7 で使える版 | MIT | C# での JSON の読み書き | Unity のみ |
| csbindgen | 1.9 系 | MIT | C# の呼び出しコードの生成 | 含まない |
| TypeScript | 7.1 系 | Apache-2.0 | Web の接続部品 | 含まない |
| cargo-nextest | 0.9 系 | MIT / Apache-2.0 | テストの実行と JUnit XML | 含まない |
| proptest | 1 系 | MIT / Apache-2.0 | 無作為の入力によるテスト | 含まない |
| .NET SDK と xUnit | 10 系 / v3 | MIT / Apache-2.0 | C# の接続部品を Linux で自動テストする | 含まない |
| cargo-mutants（採否は下の判断 2） | 27 系 | MIT | テストの抜けを見つける | 含まない |

- 乱数は外部ライブラリを使わず、核の中に実装する。ライブラリの更新で結果が変わることを防ぐため
- JavaScript のテストは、Node.js に付属の仕組みを使う
- .NET SDK は Unity のマイルストーン、TypeScript は Web のマイルストーンで導入する

### 分かっている弱点と対策
- Unity では、OS ごとの部品が必要になる。最初の版では Windows（x64）だけを保証し、組み込み例の確認の前に、人間の PC でコマンド一つで作れるようにする
- Unity の Web 出力・スマートフォン・家庭用ゲーム機での動作は、最初の版では保証しない
- Unity Editor での表示と操作は自動テストできない。C# の接続部品は .NET で自動テストし、Unity Editor では人間が確認する

## 人間に判断してほしいこと
1. 核の言語を A の Rust とし、上の構成とライブラリでよいか
2. cargo-mutants を採用するか。実装をわざと壊して、テストが失敗するかを調べる道具で、製品には含まれない。
   時間がかかるため、毎回ではなく、マイルストーンの PR を出す前に、変更した部分だけに使う

## 決定
2026-12-31、オーナーが会話で次のとおり選んだ。
1. 核の言語は A の Rust とし、上の構成とライブラリを使う
2. cargo-mutants を採用する

### 使い方
- テスト: `.claude/project.env` の `TEST_CMD`。結果報告は `target/nextest/default/junit.xml` に出る
- 受け入れテスト: `tests/acceptance/` に置き、対象のクレートの `Cargo.toml` の `[[test]]` で指定する。テスト名は `ac_2_1_01_...` の形にする
- cargo-mutants: マイルストーンの PR を出す前に、次の二つを実行する。見逃された変更（missed）があれば、テストを足すか、足さない理由を PR に書く
  - `git diff origin/main > target/m.diff`
  - `cargo mutants --in-diff target/m.diff`

## 影響
- `.claude/project.env` に、テスト・ビルド・動作確認のコマンドを設定する
- `rust-toolchain.toml` で、Rust の版を固定する
- 版番号は `Cargo.toml` の `[workspace.package]` に置く。変えたら、ビルドして `Cargo.lock` も更新する
- 配布用のビルドでも桁あふれの検出を有効にする
- 人間の Windows の PC に、Git・rustup・Visual Studio の C++ ビルドツールの導入が必要になる。Unity の確認では Unity 6.7 LTS も使う
