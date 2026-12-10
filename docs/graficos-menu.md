# Aba "Gráficos" nativa nas Configurações (`LARP_GRAPHICS_MENU`)

O módulo `crates/larp-hle/src/graphicsmenu.rs` faz as etapas G0 a G3 do estudo `RE\ui\graficos-gta6.md`. Vale só
para o build 1.0.2.1 do jogo; endereços são RVA com base `0x140000000`.

Regra seguida: a categoria Graphics está **oculta** no título, então é **desocultada** com as funções do próprio
título. Não há tela, linha nem overlay nossos. A aba, as linhas e os prefabs são os do jogo.

## O que o título tem

- A categoria Graphics tem id `0x7a62ca2d`, texto `0x9a46cdb1` e nome de tipo `"GraphicsSetting"`.
  - São 20 linhas compiladas, entre elas `GFX_MASTER_QUALITY_PRESET`, `GFX_DESIRED_FPS`, `GFX_FSR`,
    `GFX_GLOBAL_ILLUMINATION_QUALITY`, `GFX_HAIR_QUALITY` e `GFX_TESSELLATION`.
  - Há também um bloco "avançado", de categoria `0x8ad58210`.
- `0x23a5590(provider)` registra as abas, cada uma com `0x23a5790(provider, &id, nome, texto, estilo)`. Graphics
  nunca é registrada. Não há flag nem teste de plataforma: a chamada simplesmente não existe.
- `0x239d470(lista, &categoria)` monta a lista de uma aba. Percorre a árvore com o filtro `0x239deb0`, que mantém o
  nó cuja categoria (componente `0x98d5380`) é a da aba. Os nós sem categoria seguem a seção-mãe.
- O `Enabled` de cada linha é `0x231f950(&linha+0x40) && !0x231fdd0(&linha+0x40)`.
  - `0x231f950` dá 0 quando a linha tem o componente `0x98d5368`. As 20 linhas de Graphics têm.
  - `0x231fdd0` compara o valor ligado com uma constante do tipo. [I] Parece um teste de "travado nesse valor".
  - As duas funções só são chamadas por `0x23a3870` e `0x23a4e10`, ambas do menu de Configurações.
- A ligação em `linha+0x40` é `{nó, pai, ponteiro do valor}`:
  - o descritor é `*(nó+8)`;
  - o item estático fica em `+0`, o offset do membro em `+0x10`, o tipo em `+0x1c` e as flags em `+0x1e`.

## Chaves

| chave | efeito |
|---|---|
| `LARP_GRAPHICS_MENU=log` | G0 e a medição da G3. Nada é mudado |
| `LARP_GRAPHICS_MENU=1` | G0, G1 e G3, com a ponte (G2 só com `LARP_GRAPHICS_MENU_ENABLE=1`, para medir; ver etapa 6) |
| `LARP_GRAPHICS_MENU_TAB=0` | com `1`: sem a aba (G1). Serve para medir a G0 sozinha se a aba falhar |
| `LARP_GRAPHICS_MENU_ENABLE=1` | só medição: força os termos do `CanRestoreDefault` (padrão: desligado; ver etapa 6) |
| `LARP_GRAPHICS_MENU_BRIDGE=0` | com `1`: a mudança só é logada. Mede se o próprio título grava o bloco |
| `LARP_GRAPHICS_MENU_FIRST=0` | com `1`: a aba vai para o fim (padrão: primeira, antes de Controles) |
| `LARP_GRAPHICS_MENU_START=graphics` | com a aba primeiro, a tela abre nela (padrão `title`: abre em Controles, como o título) |
| `LARP_GRAPHICS_MENU_TEXT=0` | com `1`: os textos que faltam só são logados, não reinseridos |

Lançador: `tools\jogar-larp-graficos.bat`. É o `jogar-larp-nativo.bat` com o exe de `target-graficos6`,
`LARP_GRAPHICS_MENU=1` e o log em `logs\play-graficos.log`.

## Etapa 2 (05/12, depois do 1º teste)

O 1º teste mostrou a aba depois de "Conta", sem nome e sem nada visível, com 21 nós de Graphics mantidos e ~74 linhas
criadas (as de Graphics, as do bloco avançado e algumas de vídeo, todas filhas da seção).

### Por que nada aparecia: os textos foram tirados do build Xbox [B]

- Os textos da UI ficam nos bancos `data.rpf/data/lang/<idioma>_final.rpf/<nome>.#ldbmt` (`GLOBAL`, `Settings`...).
  Exemplos: `0x67e19153` "Esquema de controle" em `GLOBAL`; `0xc399a717` "Tela" em `Settings`.
- Nenhum banco, em nenhum idioma, tem `0x9a46cdb1` (nome da aba), os rótulos `GFX_*` nem as descrições das linhas
  (busca no índice do openrage). O rótulo vazio e o valor vazio deixam a linha sem nada para desenhar.
- A busca nativa é `0x37580d0(&banco, chave, cru, &banco achado) -> entrada`:
  - com banco inválido, percorre todos os bancos carregados, do mais novo ao mais velho;
  - devolve 0 quando nenhum tem a chave.
- A entrada é um objeto de 16 bytes da classe de texto do título: vtable e `char* Text` em `+8` (estrutura do parser
  `0xa8478889`, tamanho `0x10`, membro `Text` `0xb5a7cd47`, tipo string-ponteiro).
- Quem chama a busca: o objeto de texto (`0xc3f3e0` → `0xc3f5d0`) e `0x375d28c`.

### O que o módulo faz agora

| comportamento | como | nativo/construído |
|---|---|---|
| aba primeiro | `0x23a5790` do título chamado para Graphics antes da 1ª aba que o próprio `0x23a5590` registra | nativo (função do título) |
| tela abre em Controles | `0x23ad150` (abrir na 1ª aba) com Graphics na frente: índice 1 por `0x22cd730` + `0x239d1b0`, as duas chamadas da própria função | nativo |
| nome da aba e rótulos | gancho em `0x37580d0`: chave que nenhum banco tem e que é da página → entrada da classe do título (vtable aprendida da chave `0xc399a717`) com o texto | reinserido (texto nosso) |
| texto de cada linha | campo do bloco de settings da linha → `setting.<chave>.label` / `.about` do catálogo do larp (pt-BR/en, no idioma do larp) | reinserido |
| campo de cada linha | as linhas são ligadas a uma **cópia do bloco de settings inteiro**: o campo é `valor - cópia`, e a cópia sai da 1ª linha de Graphics (`membro + 0x460`) | medido no 1º teste |
| ponte | qualquer linha cujo campo tenha opção no larp (GI `0x4a8`, tesselação `0x4d0`, TAA `0x4cc`, avançadas...) → `change_from_title_menu`; Desired FPS → `frame_rate`; FSR → `upscaler` | construído |
| diagnóstico | `R row of tab ...`: classe, rótulo, conversor `+0x34`, estilo `+0x58` de cada linha de Graphics e das 24 primeiras de Tela, para comparar | log |

Campos medidos no 1º teste (linha → campo do bloco): `0x6896de76` → `+0x494`, `0x19c1ad65` → `+0x498`,
Desired FPS → `+0x49c`, `0x89163eb1` → `+0x4a0` (sombra do sol), FSR → `+0x4a4`, GI → `+0x4a8`, Preset → `+0x4ac`,
Hair → `+0x4b0` (não `0x520`), `+0x4b4..+0x4dc` iluminação, sombra local, espelho, partículas, reflexo, SSS, TAA,
tesselação, textura, volumétricos, água; avançadas de `+0x4f0` a `+0x618`; vídeo `+0x644`, `+0x648`, `+0x65c`, `+0x664`.
Sem nome conhecido: `+0x494`, `+0x498` (0..4, conversor `0xa24f3f28`), `+0x510`, `+0x578`, `+0x598`, `+0x5bc`, `+0x5c0`,
`+0x5e4`, `+0x5fc`, `+0x600`, `+0x644`, `+0x648`, `+0x65c`: aparecem como "Opção gráfica +0x...".

### Linhas a procurar no teste

- `graphics menu: G0 settings opened: 9 tabs registered: 0:graphics 7a62ca2d ...; G1 Graphics tab added: yes, first`;
- `graphics menu: G1 the screen opens on tab 1 (controls 1b243adf)`;
- `graphics menu: T the title's text entry class learnt from key 0xc399a717 ("Tela")`;
- `graphics menu: T text 0x9a46cdb1 reinserted: "Gráficos"` e uma por rótulo/descrição;
- `graphics menu: T the page asked for text 0x...: in no database` → as chaves que ainda faltam (textos dos valores,
  conversores). É a lista da próxima etapa;
- `graphics menu: R row of tab graphics ...` contra `R row of tab display ...`: classe e conversor de cada linha.

## Etapa 3 (06/12): textos dos valores, nomes, ordem do RDR2

### Textos dos valores [B]

- O valor de uma linha é escrito pela conversão do registro `data.rpf/data/ui/loose/valueConversions.#mt`, que o
  build Xbox manteve. A conversão é a chave em `linha+0x58`.
- Linhas de qualidade (tipo `0xe` do enum de níveis `0x6d70d18`): a fábrica `0x23a1050` lhes dá a classe `0x61caee0` e
  `+0x58 = 0xff1c2a78`. Essa conversão leva o nível 0..5 às chaves `0xd4f738df`, `0x5c989df7`, `0x9c1cc48d`,
  `0x50a5e9c8`, `0xc7506fee` e `0x1a2c3409`, que nenhum banco tem. O gancho de texto agora as dá: Baixo, Médio, Alto,
  Ultra, Personalizado e Especial.
- O tipo de linha (`+0x34`) é o enum `.rdata 0x6307340`. Pelo joaat com caixa:
  - 0 `Default`, 1 `Slider`, 2 `Stepper`, 3 `StepperRaw`, 4 `StepperNoLabel`;
  - 5 `Dropdown`, 6 `Toggle`, 7 ?, 8 `Button`, 9 `Custom`.

  São as chaves do dicionário de prefabs da tela (`000141`). `GraphicsPreset` (`0x511fb854`) não é produzido pelo
  código.
- **Pendente:** FSR (`+0x58 = 0x5921450d`) e `+0x498` (`0xa24f3f28`) apontam para conversões que **não existem** no
  registro. O valor dessas duas linhas fica sem texto até a conversão ser reinserida.

### Nomes das linhas sem opção no larp [I]

As partes do bloco estão em ordem alfabética pelo nome PC: `desiredFps`, `directionalShadowQuality`, `fsr`... até
`waterQuality`. Um campo entre dois conhecidos é o ajuste do RDR2 (`Documents\Rockstar Games\Red Dead Redemption 2Settings\system.xml`) que cai entre eles:

| campo | nome dado |
|---|---|
| `+0x494` | oclusão de ambiente |
| `+0x498` | filtragem anisotrópica (0..4) |
| `+0x578` | iluminação de partículas |
| `+0x598` | resolução volumétrica distante |
| `+0x5c0` | sombra do terreno |
| `+0x5e4` | resolução volumétrica próxima |
| `+0x5fc` | refração da água |

Seguem como "Opção gráfica +0x…": `+0x510`, `+0x5bc`, `+0x600`, `+0x644`, `+0x648`, `+0x65c`.

Os cabeçalhos de seção são `0x9a46cdb1` "Gráficos", `0xe195934b` "Gráficos avançados" e `0x28a43c76` [I] "Vídeo".

### Ordem do RDR2

- Gancho em `0x239e0a0`, que o `0x239d470` chama logo depois da varredura. Antes de o título ordenar as seções, as
  linhas de cada seção da aba Gráficos são postas na ordem do RDR2, pelo campo do bloco (`ORDER`):
  - predefinição, taxa de quadros, upscaler, textura, anisotrópica, iluminação, GI, sombra, sombra distante, AO,
    reflexo, espelho, água, volumétricos, partículas, tesselação, cabelo, SSS e TAA;
  - depois a lista avançada do RDR2;
  - o que o RDR2 não tem vem em seguida, na ordem do título.
- Linhas sem campo (cabeçalhos) ficam na frente.
- Chave: `LARP_GRAPHICS_MENU_ORDER=0` deixa a ordem do título.
- Linha de log: `graphics menu: O Graphics rows put in RDR2's order: sections 9a46cdb1: N rows, M moved; …`.

### Pendente

- Conversões de FSR e `+0x498`.
- Nomes de 6 campos.
- Tratador de `RunBenchmark`.
- Trava "Configurações avançadas bloqueadas" do RDR2.

## Etapa 4 (06/12, depois do teste com o `target-nativo8`)

O teste mostrou a aba em 1º lugar, com 76 linhas, rótulos, sliders, steppers e os textos dos níveis. Ainda faltavam
duas coisas:
- linhas com rótulo vazio (um stepper "3 / 9" e dois "Ultra 4/4");
- 7 chaves que a página pediu e nenhum banco tem.

### De quem são as 7 chaves [B: componente `0x98d534c` dos itens em `items.txt`]

| chave | é | linha (campo) |
|---|---|---|
| `0xf45efb84` | descrição | `+0x510` |
| `0xd68324f2` | descrição | `+0x5e4` |
| `0xd56256b3` | descrição | `+0x644` |
| `0xd1968c6c` | descrição | `+0x598` |
| `0x4d14a412` | descrição | `+0x5fc` |
| `0x17ff61df` | descrição | `+0x578` |
| `0x8ef0e277` | descrição (sem dono em `items.txt`) | coberta pela regra geral |

Todas eram descrições de linhas cujo campo não tem opção no larp, e o texto delas não era registrado. Agora toda linha
tem descrição:
- a do catálogo do larp, quando o campo tem opção;
- senão, a nossa (`FIELD_TEXTS`);
- senão, uma genérica ("Ajuste do jogo em +0x… do bloco de configurações; efeito ainda não medido").

### Rótulos vazios [B]

Algumas linhas têm item estático **sem** componente de rótulo (`0x98d5348`), e então o título deixa `linha+0x1c = 0`.
Ficam vazias as linhas de `+0x564`, `+0x568`, `+0x57c`, `+0x580`, `+0x5d0`, `+0x5f0` e `+0x5f4`.

Na saída de `0x23a4e10`, uma linha de Graphics com `+0x1c == 0` recebe a chave nossa
`joaat("LARP_GFX_LABEL_<campo>")` no `Name`, com o texto do campo. O mesmo vale para `+0x20` com
`LARP_GFX_DESC_<campo>`. Linha de log: `T row of block field +0x… had no label: key … of ours in its Name`.

### Nomes dos 6 campos restantes [I, marcado no próprio texto]

| campo | nome dado | base |
|---|---|---|
| `+0x510` | "Opção avançada +0x510 (sem par no RDR2)" | nenhum ajuste do RDR2 cai entre `directionalScreenSpaceShadowQuality` e `furDisplayQuality` |
| `+0x5bc` | "Opção avançada +0x5bc (inferido: sombras)" | fica entre `ssroSampleCount` e `transferQueuesEnabled` |
| `+0x600` | "Opção da água +0x600 (inferido)" | fica entre `waterRefractionQuality` e `waterSimulationQuality` |
| `+0x644` | "Adaptador de vídeo (inferido)" | ordem de `video` no RDR2: `adapterIndex` |
| `+0x648` | "Saída de vídeo (inferido)" | ordem de `video` no RDR2: `outputIndex` |
| `+0x65c` | "Opção de vídeo +0x65c (inferido: modo de janela)" | fica depois do tamanho da tela |

Os rótulos `GFX_*` dessas linhas não saíram por força bruta. Tentei `GFX_` + nomes do `system.xml` do RDR2, nomes do
larp e até 3 palavras de um vocabulário de ~160.

## Etapa 5 (06/12): fechamento estático

### Valores de FSR e de `+0x498` [B]

- As conversões que as linhas pedem foram tiradas do registro do Xbox (`data/ui/loose/valueConversions`):
  - `GFX_FSR` pede `0x5921450d`;
  - a linha `+0x498` pede `0xa24f3f28`.
- O mesmo registro manteve conversões que nada usa: nenhuma referência no `.text`/`.data`, nos dados de UI ou nos
  itens de configurações. Nenhuma chave de texto delas existe em banco algum, de nenhum idioma (conferido no índice
  do openrage). São as conversões do PC que ficaram para trás.
- Na saída de `0x23a4e10`, a linha recebe uma delas no conversor `+0x58` (`OWN_CONVERSIONS`), e as chaves dela
  recebem nossas palavras:
  - FSR → `0x3726cccf`, com os textos AA nativo, Qualidade, Equilibrado, Desempenho e Desempenho máximo. [I] É a
    ordem dos modos do AMD FidelityFX na API (`NATIVEAA`=0 ... `ULTRA_PERFORMANCE`=4); a linha vai de 0 a 4 e o
    título traz `amd_fidelityfx_upscaler_xbox.dll`;
  - `+0x498` → `0x6959b361`, com os textos Desligada, 2x, 4x, 8x e 16x.
- Ponte: o modo FSR vira a escala do upscaler do larp (`upscaler_mode`): nativo 1.0, qualidade 2/3, equilibrado 0.58,
  desempenho 0.5 e desempenho máximo 1/3. É o efeito real, porque o upscaler do título é substituído pelo do larp.
- Log: `graphics menu: V row of block field +0x4a4: conversion 0x5921450d (not in the registry) -> 0x3726cccf`.

### Trava das avançadas: decisão de não travar

- No RDR2, `advancedGraphics.locked` deixa a seção bloqueada até o jogador destravar.
- O GTA VI não tem linha nem campo conhecido para isso: nenhuma linha está ligada a `+0x4e0..+0x4ec`.
- A seção "Gráficos avançados" fica sempre liberada. Os valores só chegam ao jogo pela ponte (opções do larp, com os
  mesmos limites do F10).

### RunBenchmark (fora de escopo) [B]

- `uiInputMessageRunBenchmark` só existe no contexto de entrada (`000405`).
- Nenhuma tela nem prefab de `ui_content.rpf` tem comportamento que o use (`grep` nos 1166 XML).
- Por isso o atalho RS "Executar benchmark" não aparece no rodapé, e RS não faz nada visível. Nada a fazer.

### Serviço de texto comum

- `install_text_service(base)` põe o gancho em `0x37580d0` uma vez. Fica ligado com `LARP_GRAPHICS_MENU` ou, mesmo sem
  ele, com `LARP_NATIVE_MOUSE_LOOK=1`.
- `register_text_provider(fn(u32) -> Option<&'static str>)` registra os textos de qualquer módulo, de qualquer aba.
  O `crate::mousesens::own_text` (sensibilidades do mouse, aba Controle) já vem registrado.
- Ordem de consulta para uma chave que nenhum banco tem: os provedores, depois a página Gráficos.
- As entradas são guardadas por chave e idioma do larp: trocar o idioma no F10 dá as palavras novas.

### Ponto de extensão: linhas de outros módulos (vídeo e texturas, etc.)

```rust
larp_hle::graphicsmenu::add_extra_rows(vec![ExtraRow {
    id: "resolution",
    section: ExtraSection::Video,          // Graphics | Advanced | Video
    after: Some(0x664),                    // a linha do título que ela segue (campo); None: no fim
    label: ("Resolution".into(), "Resolução".into()),
    about: ("…".into(), "…".into()),
    kind: ExtraKind::Stepper(vec![("1920x1080".into(), "1920x1080".into()), …]), // ou ExtraKind::Toggle
    read: || /* índice atual */ 0,
    write: |i| { /* aplicar pelo caminho do F10 */ },
}]);
```

- Na montagem da lista de Gráficos (dentro de `0x239e0a0`, logo depois da varredura), cada linha extra é construída
  como o filtro faz:
  - fábrica `0x23a1050`, depois `vt+0x38` e `vt+0x40`;
  - entra no array da seção, que cresce por `0x22be480` quando cheio.
- A linha parte do nó de uma linha doadora do mesmo tipo: um stepper vem de "Qualidade de textura" (`+0x4d4`, tipo
  `0xe`); um toggle vem de "Computação assíncrona" (`+0x4f0`, bool).
- A ligação aponta para um valor nosso, e não para o bloco. Rótulo e descrição levam chaves nossas.
- O conversor é uma das 7 conversões guardadas e sem uso: até 10 valores; 7 steppers no total. O intervalo vai de 0
  a n-1.
- A cada 2 quadros o valor é lido. Mudou, chama `write`.
- Sem linhas registradas, nada disso roda.
- [I] O "restaurar padrão" de uma linha extra pode gravar o padrão da linha doadora. O módulo recebe isso como um
  `write` comum.

### Script do dump do RDR2 (retirado)

Havia um script que tirava rótulos e descrições do RDR2 de PC e os gravava em `FIELD_TEXTS`. Ele nunca foi rodado e,
em 09/12, saiu da árvore: os textos da página são todos nossos (ver "Textos das linhas", abaixo). Os nomes dos campos
vêm das estruturas de parser do próprio título (etapa 6).

### Textos das linhas (09/12)

Nenhum texto da página é copiado do RDR2 nem de outro jogo. O título guardou as chaves das linhas de PC
(`GFX_TXTQ`, `AGFX_WATERREFLECTION`...), mas não os textos. Cada chave recebe palavras nossas, em inglês e português,
que dizem o que a linha faz neste port:
- `OWN_ROW_TEXTS` (`graphicsmenu.rs`): 78 textos pelas chaves do título (39 pares de rótulo e descrição);
- `FIELD_TEXTS` (`graphicsmenu.rs`): as linhas cuja chave não está em `OWN_ROW_TEXTS`, pelo campo do bloco;
- `OWN_TEXTS` (`graphicsmenu.rs`): cabeçalhos de seção e nomes dos níveis (palavras genéricas);
- `videooptions.rs` (provedor de texto, vem antes): as linhas de vídeo e textura, com as mesmas palavras de
  `OWN_ROW_TEXTS` para as mesmas chaves (o teste `the_same_words_as_the_page_for_the_same_keys` confere), mais
  Proporção e Modo de exibição, que só ele tem.

### Revisão de robustez (estática)

| situação | comportamento |
|---|---|
| abrir/fechar Configurações várias vezes | o registro da aba, o "abrir em Controles", os textos, as conversões e as linhas extras refazem-se a cada `0x23a5590`/montagem; entradas de texto e células ficam vivas para sempre (poucas e pequenas) |
| trocar de aba | `LIST_CATEGORY` acompanha; as linhas extras só entram na lista de Gráficos |
| trocar o idioma do larp (F10) | entradas novas por idioma; as do título não mudam (o larp não muda o idioma do jogo) |
| restaurar padrão (F) / um (Shift) | o título grava os padrões na cópia do bloco; a vigia vê a mudança e a ponte leva às opções do larp |
| aplicar | o diff do bloco aplicado continua no log (G3) |
| jogo sem a build 1.0.2.1 | conferência de bytes: nenhum gancho, um `warn` |
| outro módulo com detour na fábrica `0x23a1050` (`mousesens`) | conferência a partir de +7; a chamada passa pelo detour dele |

## Etapa 6 (06/12): `Enabled` é nativo; G2 desligada [B]

Achado do agente de sensibilidade do mouse, conferido aqui:
- `+0x3a`, que `0x231f950 && !0x231fdd0` alimenta em `0x23a3870`/`0x23a4e10`, é o **`CanRestoreDefault`**. A
  propriedade avisada é `0x654f7df1` = joaat com caixa de "CanRestoreDefault".
  - `0x231f950` dá 0 para itens com a marca `0x98d5368`, que é "não restaurável".
  - `0x231fdd0` diz "está no padrão".
- O **`Enabled`** é `+0x39` (propriedade `0x769b5cd3`). Vem do estado `+0x38` que `0x23a36d0` calcula pelo componente de
  condição `0x98cbba0` = `{id1, quer1, id2, quer2}` (bytes):
  - pergunta ao gerenciador `vt+0xf8` = `0x2243190(gerenciador, id, bloco)`;
  - estado 2 = oculta (`id2` não bate), 1 = desabilitada (`id1` não bate), 0 = normal.
- Condições das linhas de Gráficos e do avançado (componente lido nos itens):

  | item (getter) | condição | o que o título testa |
  |---|---|---|
  | `GFX_FSR` `0x3e35870` | `id1 0x17`, quer 1 | TAA (`+0x4cc`) diferente de 0 |
  | nitidez `0x3e33fa0` (`+0x5b4`) | `0x15`, quer 1 | TAA diferente de 0 |
  | sombra de transparentes `0x3e341f0` (`+0x59c`) | `0x1e`, quer 1 | `+0x5a0` ou `+0x5a9` |
  | `0x3e330e0`, `0x3e33190` | `0x0a`, quer 1 / 0 | `0x0a` não tem caso no console (dá 0) |

  São dependências entre ajustes, não condições de plataforma. O título já as aplica, então não há condição para
  responder no detour de `0x2243190` do `mousesens`. A `0x0a` sem caso é o único "falso fixo" do console: não se sabe
  o que era no PC, por isso não é forçada.
- Correção: a G2 (forçar os dois termos) fica **desligada por padrão**. `LARP_GRAPHICS_MENU_ENABLE=1` a liga só para
  medir.
  - Com ela ligada, "restaurar padrão" e "restaurar todas" ficavam oferecidos em linhas que o título marca como não
    restauráveis.
  - [I] É candidata ao crash `0x80000003` ao sair do menu: restaurar o padrão de um item sem padrão pode cair num
    `int3`. O log da próxima rodada, sem a G2, decide.
- O log `R row ...` agora mostra `state +0x38`, `Enabled +0x39` e `CanRestoreDefault +0x3a`.
- O gancho em `0x231f950` continua, só para observar: ele vigia o valor e aprende os textos da linha. O título recebe
  a resposta original.

### Nomes reais dos campos [B] (substitui as inferências das etapas 3 a 5)

- As partes do bloco têm estrutura de parser no exe: graphics `0x299f3ebe` (`.data 0x6c37020`, 28 membros a partir de
  `+0x460`), advancedGraphics `0x66dc3753` (`0x6c38590`, 80 membros a partir de `+0x4E0`) e video `0xb8861789`
  (`0x6c38b20`, 9 membros a partir de `+0x628`).
- Cada membro guarda o joaat **com caixa** do nome. Os nomes do `system.xml` do RDR2, do larp e do
  `systemsettings.ymt` do RDR2 resolvem 94 dos 117 membros; com força bruta, mais alguns (`fsrSharpen`, `mapMSAA`,
  `vehicleHDCount`, `rtLODLightShadows`, `texLodScale_Global`).
- Correções sobre as inferências:

  | campo | antes | real |
  |---|---|---|
  | `+0x494` | oclusão de ambiente | `ambientLightingQuality` |
  | `+0x510` | sem par | `fsrSharpen` |
  | `+0x5fc` | refração da água | `waterReflectionQuality` |
  | `+0x600` | ? | `waterRefractionQuality` |
  | `+0x65c` | modo de janela | `tripleBuffered` |
  | `+0x644` / `+0x648` | inferidos | `adapterIndex` / `outputIndex` |

  Confirmados: `+0x498` `anisotropicFiltering`, `+0x4a4` `fsrQuality`, `+0x4b0` `hairQuality`, `+0x578`, `+0x598`,
  `+0x5c0` e `+0x5e4`.
- Único sem nome: `+0x5bc` (membro `0xdcfd7006`), que fica rotulado como tal.

### Integração com o `videooptions` (vídeo e texturas)

- A ponte pergunta primeiro a `crate::videooptions::field_changed(campo, valor)`. Se ele trata o campo (`+0x644`,
  `+0x648`, `+0x65c`, `+0x664`, `+0x4d4`, `+0x498`, `+0x594`), a ponte genérica não age.
- Depois da varredura e antes da ordenação, as linhas `+0x644`/`+0x648` recebem `field_range`. As linhas com
  `field_shown` mostram o valor do host: ele é gravado na linha (`+0x68`, `+0x78`) e no campo da cópia do bloco, e a
  vigia o toma como ponto de partida.
- Só nas classes de stepper com essa forma, conferidas pela vtable: nível `0x61caee0` e sem sinal `0x61cad60`.
- As 4 linhas extras dele (Resolução, Taxa, Proporção, Modo de tela) e o provedor de texto entram pelas APIs da
  etapa 5.

### Segurança dos tipos e conferência robusta

- Cada linha é conferida antes de qualquer leitura ou escrita (`is_row`): as vtables secundárias `0x61c5df0` em `+8` e
  `0x61c5e20` em `+0x10`, postas por `0x23a3230` em toda linha da lista, e a memória legível até `+0x80`.
- As faixas (`+0x6c..+0x7c`) só são gravadas nas duas classes de stepper. Os arrays de seção só são lidos e permutados
  quando `contagem <= capacidade`.
- Nenhum módulo meu grava em `.rdata`/`.data` do título, nem em `0x674c4bc` ou `0x67653bc`. As escritas são: campos de
  linhas conferidas, os arrays de seção da lista em montagem, a cópia do bloco que as linhas ligam e memória nossa.
- A conferência de bytes aceita o que outros módulos deixam:
  - um detour do `larp_loader` no início (`E9` + `CC`, até 19 bytes);
  - uma chamada direta com alvo trocado por patch de call-site (`keymapscreen`).

  Com isso não depende da ordem de instalação.
- O erro da rodada integrada foi meu: comparava os bytes de `0x23a1057` no endereço `0x23a1050`. Corrigido.

## Ganchos

Antes de escrever, os bytes de cada função e de cada referência usada são comparados com os do 1.0.2.1:
- os 9 bytes do `mov rdx, gs:[0x58]` de `0x231f950`, que o loader reescreve, ficam fora da comparação;
- se algum byte não bater, sai um `warn` e nenhum gancho é posto.

| função | gancho | etapa |
|---|---|---|
| `0x23a5790` | anota cada aba registrada | G0 |
| `0x23a5590` | depois da original, chama `0x23a5790(provider, &0x7a62ca2d, joaat("graphics") = 0xbc098ed9, 0x9a46cdb1, DEFAULT = 0xe4df46d5)`, de modo que a aba entra por último. Loga a lista de abas | G0, G1 |
| `0x239d470` | guarda a aba cuja lista está sendo montada e resume a contagem no fim | G0 |
| `0x239deb0` | conta, por categoria, os nós vistos e os mantidos | G0 |
| `0x231f950` | devolve 1 para as linhas de Graphics e do avançado. São as que têm categoria própria, ou as sem categoria enquanto a lista montada é de Graphics ou do avançado. Começa a vigiar o valor (G3) | G2, G3 |
| `0x231fdd0` | devolve 0 para as mesmas linhas. Loga o que o título disse | G2 |
| `frame_settings_mgr_apply`, pela entrada de `crate::settings::applying` | compara o bloco aplicado com o anterior, antes de o larp pôr os seus valores | G3 |
| condição do update do gerenciador, por `crate::settings::asking` | a cada 2 quadros lê os valores vigiados. Em cada mudança, loga e (ponte) chama `crate::settings::change_from_title_menu`, o mesmo `change` do F10 | G3 |

### Ponte (G3) para as opções do larp

| linha | opção do larp |
|---|---|
| `GFX_MASTER_QUALITY_PRESET` (float) | `graphics_quality_preset` (`0x4ac`; nenhum leitor conhecido) |
| `GFX_DESIRED_FPS` | `frame_rate` (`0x660`; o larp só aceita 30, 40 e 60, e outro valor é logado e não é dado) |
| `GFX_FSR` | `upscaler` (0 = off/do título, 1 = dlss, 2 = fsr, 3 = dittosr; o 4 só é logado) |
| `GFX_GLOBAL_ILLUMINATION_QUALITY` | `global_illumination_quality` (`0x4a8`) |
| `GFX_HAIR_QUALITY` | `hair_simulation_quality` (`0x520`) |
| `GFX_TESSELLATION` | `tessellation` (`0x4d0`) |
| as outras 14 linhas e o avançado | só log (`no option of the layer for it`) |

A ponte segue o mesmo caminho do F10:
- grava em `settings.ini`;
- se a opção vale "na hora" e fica no bloco, entrega ao gerenciador do título;
- se não, vale no próximo início.

Atenção: o larp escreve os seus valores em todo apply. Se `settings.ini` fixa, por exemplo, `tessellation`, uma
escrita do título nesse campo é desfeita no apply. A ponte resolve isso trocando o valor do próprio larp. Para medir
o título puro, use `LARP_GRAPHICS_MENU_BRIDGE=0` e deixe essas opções em `default` no F10.

## Linhas do log, em ordem de teste

1. Início:
   - `graphics menu: hook placed` (6 vezes);
   - depois `graphics menu: on (G0 log, G1 Graphics tab, G2 rows enabled, G3 bridge ...)`.

   Se aparecer `graphics menu: not build 1.0.2.1's code`, os bytes não bateram e nada foi posto.
2. Ao abrir as Configurações: `graphics menu: G0 settings opened: N tabs registered: 0:controls 1b243adf ...;
   G1 Graphics tab added: yes, last, by the title's 0x23a5790`. Com a G1 ligada a lista deve terminar em
   `graphics 7a62ca2d`.
3. Em cada aba aberta: `graphics menu: G0 list of tab <aba> ... built: graphics nodes N (kept K), advanced nodes M
   (kept J); all: ...`.
   - O esperado é N = 20 (ou 21, contando a entrada do avançado) e M por volta de 29. Na aba Graphics, K = N.
   - Se der `graphics menu: G0 no Graphics/advanced node in the settings tree`, os blocos não foram instanciados no
     Xbox (T5 do estudo) e a aba ficaria vazia.
   - Na primeira vez sai uma linha `graphics menu: G0 node GFX_... (getter ..., category ..., section ...,
     integer 0..3, disabled mark 5368 yes)` por nó.
4. Ao entrar na aba Graphics:
   - `graphics menu: G2 row enabled: 0x231f950 -> 1 (the title said 0) for ...`;
   - `graphics menu: G2 row ...: 0x231fdd0 = 0|1 (1 = locked)[, made 0]`. Isso diz se o 2º termo (T3) precisava do
     gancho.
5. Na mesma entrada: `graphics menu: G3 watching GFX_... at 0x... (type 0x.., member +0x.., now V; in the settings
   manager's current block at +0x4d0 = tessellation | not in the settings manager's current block (...))`. Essa linha
   já responde onde a página guarda o valor.
6. Ao mudar uma linha (Tessellation, GI, Desired FPS, uma de cada vez):
   - `graphics menu: G3 the page changed GFX_TESSELLATION: 2 -> 3 (...)`;
   - depois `graphics menu: G3 bridge GFX_TESSELLATION = 3 -> the layer's tessellation: ...`;
   - depois, do larp: `settings       menu: tessellation ... -> ..., at once` e `settings       given at once to the
     title's settings manager`;
   - por fim `graphics menu: G3 settings block applied, 1 fields changed: +0x4d0 tessellation 2 -> 3`.

   Com `LARP_GRAPHICS_MENU_BRIDGE=0`:
   - se ainda aparecer `G3 settings block applied ... +0x4d0`, o título grava sozinho (caso G3a);
   - se não aparecer, é a ponte que liga o valor (caso G3b).
7. `GFX_FSR`: `-> the layer's upscaler: upscaler -> fsr (...)`. O larp aplica no reset de quadro
   (`When::Reset`).

## Hipóteses ainda abertas

- [I] `0x231fdd0` é "travado em um valor". O log de 4. decide.
- [I] O ponteiro em `ligação+0x10` é o valor que a linha mostra (`0x23a3550` liga `linha+0x68` a ele com tipo
  `0xe`, de 4 bytes). As linhas G3 decidem.
- [I] As linhas sem categoria só são tratadas como de Graphics enquanto a última lista montada é de Graphics ou do
  avançado.
- O título da aba pode sair vazio ou como hash, se `0x9a46cdb1` não estiver no banco de textos (T1).
- A sub-página "Avançado" (`0x3e32b30`, seção `0xe195934b`) fica habilitada. O que ela faz ao ser escolhida está
  em aberto (G2 do estudo).

## Vídeo e texturas (06/12)

Módulos: `crates/larp-hle/src/videooptions.rs` (linhas, textos, aplicação) e `crates/larp-gpu/src/display.rs`
(DXGI, intervalo de apresentação, monitor, anisotropia, esticar). Gabarito: o `system.xml` do RDR2 (grupos `video`,
`graphics`, `advancedGraphics`) e as sessões `RE\ui\rdr2-tour\sessao-2026-12-05-2325/-2345`.

### Os nomes dos campos de vídeo [B]

Lidos da estrutura de parser do título (registros de membro em `.data 0x6c375xx..0x6c376xx`; estrutura `0xb8861789`,
tamanho `0x40`, em `+0x628`; a de gráficos é `0x299f3ebe`, tamanho `0x80`, em `+0x460`). Joaat com caixa dos nomes:

| campo | nome | tipo |
|---|---|---|
| `+0x638` | `uiOverlay` | bool |
| `+0x63c` | `uiResolution` | largura, altura |
| `+0x644` | `adapterIndex` | u32 |
| `+0x648` | `outputIndex` | u32 |
| `+0x64c` | `refreshRate` | `numerator`, `denominator` |
| `+0x654` | `resolutionFullscreen` | largura, altura |
| `+0x65c` | `tripleBuffered` | bool |
| `+0x660` | `frameRateLimit` | u32 |
| `+0x664` | `vSync` | u32; a linha da página vai de 0 a 2, como no RDR2 |
| `+0x494` | `ambientLightingQuality` | nível |
| `+0x498` | `anisotropicFiltering` | u32 de 0 a 4 |
| `+0x4d4` | `textureQuality` | nível de 0 a 3 |

Duas correções do que a etapa 3 inferiu: `+0x65c` é o buffer triplo (não o modo de janela) e `+0x494` é a iluminação
ambiente (não a oclusão). O título **não** tem `windowed`, `screenWidth/HeightWindowed` nem proporção: o build Xbox não
tem janela. Essas linhas são construídas.

### Opção por opção

| opção | RDR2 | GTA VI | como ficou |
|---|---|---|---|
| Placa de vídeo | `video.adapterIndex` | `+0x644`, linha nativa sem faixa | nativo: mostra as placas (DXGI) e a em uso; a escolhida vale ao reiniciar (o `D3D12CreateDevice` do larp a recebe; se faltar, a primeira), guardada (`adapter`, `LARP_ADAPTER`). HDR e o teste do Streamline perguntam pela mesma placa |
| Monitor | `video.outputIndex` | `+0x648`, linha nativa sem faixa | nativo: lista DXGI; trocar move a janela na hora (sem borda continua sem borda) e guarda o nome do monitor |
| Resolução | `screenWidth/Height`, `resolutionIndex` (modos DXGI) | `resolutionFullscreen` (`+0x654`), sem linha | construída: os 5 tamanhos do título até o tamanho do monitor; vai para a opção `resolution` do larp (próximo início, como no F10) |
| Taxa de atualização | `refreshRateIndex` (cinza fora da tela cheia exclusiva) | `refreshRate` (`+0x64c`), sem linha | construída, cinza: mostra a taxa da área de trabalho, que vale em janela e sem borda |
| Proporção | `fwuiSettingsItemInfo_AspectRatio` | não existe | construída: Automática (16:9 com barras) / Esticar → `display::set_stretch` na hora e `stretch` guardado |
| Modo de tela | `video.windowed` (0 tela cheia, 1 janela, 2 sem borda) | não existe | construída: Janela / Tela cheia (sem borda) → `display_mode` do F10 (guarda) e `set_borderless` na hora. Sem tela cheia exclusiva no host (flip model) |
| VSync | `video.vSync` 0..2 | `vSync` (`+0x664`), linha nativa 0..2 | nativo: intervalo de `Present` do larp (0 = como hoje, com tearing; 1; 2), na hora, também na geração de quadros; guardado |
| Buffer triplo | `video.tripleBuffered` | `+0x65c`, linha nativa | nativo: 3 buffers na cadeia de troca (`BufferCount`, também no `ResizeBuffers`), fixo na partida: vale ao reiniciar, guardado (`triple_buffer`, `LARP_TRIPLE_BUFFER`). Os buffers são pegos pelo índice corrente a cada quadro (host e DLSS-FG), sem tabela de 2. Com o Streamline vale a contagem dele (`LARP_SL_BUFFERS`). Um quadro a mais de atraso |
| Qualidade das texturas | `graphics.textureQuality` | `+0x4d4`, linha nativa 0..3 | nativo: grava o campo (opção `texture_quality`) e liga o detalhe de textura real do larp (`texture_detail`): Ultra = cheio, Alta = 1 nível abaixo, Média/Baixa = 2 |
| Filtragem anisotrópica | `graphics.anisotropicFiltering` | `+0x498`, linha nativa 0..4 | nativo: 0 = desligada (1x), 1..4 = 2x..16x nos samplers que o título cria (os anisotrópicos e os trilineares comuns); sem escolha guardada = do jogo; guardado |
| Escala de resolução | `advancedGraphics.scalingMode` | `scalingMode` (`+0x594`), linha nativa | nativo: a ponte já existente (`scaling_mode`); o módulo dá os textos (1/1, 1/2, 2/3...) |

Guardado = `menu_style.ini` ao lado do `settings.ini` (`vsync`, `anisotropy`, `monitor`, `adapter`, `triple_buffer`,
`display_mode`, `stretch`). Variáveis que vencem: `LARP_VSYNC`, `LARP_ANISOTROPY`, `LARP_MONITOR`, `LARP_ADAPTER`,
`LARP_TRIPLE_BUFFER`, `LARP_DISPLAY_MODE`, `LARP_STRETCH`.

VSync do host: uma fonte só, a linha nativa de VSync (`field_changed(0x664)`) ou `LARP_VSYNC`. O `sync_interval` do
F10 é o ritmo do próprio título e não mexe no `Present`; a qualidade de textura do F10 não mexe no `texture_detail`.

### Ligação com a aba

O que o módulo já faz sozinho, pela API pública de `graphicsmenu.rs`, chamada em `videooptions::loaded()` (no fim de
`settings::load`, antes do título rodar):
- `add_extra_rows(videooptions::extra_rows())`: Resolução, Taxa de atualização, Proporção e Modo de tela.
  - São 4 steppers da seção Vídeo, depois da linha do monitor (`after: Some(0x648)`), na ordem do RDR2.
  - `read` dá o estado do host e `write` aplica com `videooptions::choose`.
  - Usam 4 das 7 conversões sem uso: 5, 2, 3 e 3 valores.
- `register_text_provider(videooptions::provided_text)`: rótulos e descrições das linhas nativas de vídeo e textura,
  pelas chaves do próprio título medidas no `play-nativo.log` de 06/12. Exemplos: `0xff7f05de`/`0xd56256b3` placa,
  `0x51b058b3` monitor, `0x43998925` buffer triplo, `0xfb0e70c2` VSync, `0x78f76acc` textura, `0x19c1ad65` anisotrópica,
  `0x0bf61c5c` escala e `0x6896de76` iluminação ambiente. Os provedores vêm antes de `FIELD_TEXTS`, então estes textos
  valem.

O que o `graphicsmenu.rs` precisa chamar (agente da aba):
1. **Ponte.** No começo de `bridge()`:
   `if let Some(at) = field && let Some(said) = crate::videooptions::field_changed(at, raw) { log; return; }`.
   - Cobre `+0x644`, `+0x648`, `+0x65c`, `+0x664`, `+0x4d4`, `+0x498` e `+0x594`. Com `Some`, a ponte genérica não deve
     rodar.
   - Sem isso, placa, monitor, VSync, buffer triplo, anisotrópica e o detalhe de textura real não fazem efeito: a ponte
     genérica só grava os campos do título (e o VSync iria para `sync_interval`, `When::Reset`, com reset de quadro).
2. **Faixas.** As linhas de `+0x644`/`+0x648` não têm os componentes `0x98d4ab8`/`0x98d4abc`. Use
   `videooptions::field_range(campo)` → `(0, n-1)`.
3. **Valor mostrado.** Ao montar a lista, se `videooptions::field_shown(campo)` der `Some(v)`, escreva `v` na cópia do
   bloco nesse campo, na thread da UI. Assim a linha mostra o estado do host: monitor da janela, VSync do larp, nível de
   textura e anisotropia aplicados.
4. **Conversão de `+0x498`.** O valor 0 da conversão `0x6959b361` ("Desligada") bate com o módulo: 0 = desligada.

Ordem (`videooptions::ORDER`, a do `system.xml` do RDR2): placa, monitor, resolução, taxa, proporção, modo de tela,
VSync, buffer triplo, textura, anisotrópica, escala.

### Linhas do log

- No início: `video options: adapters: 0 NVIDIA ...; monitors: 1 \\.\DISPLAY1 on adapter 0 (2560x1440, 144 Hz, N modes,
  largest ...); vsync ..., anisotropy ...`.
- Em cada troca: `video options: page row <nome RDR2> (+0x...) = V: ...`. Depois, conforme a opção:
  - `display: vertical sync on, every 1 refresh(es)`;
  - `display: anisotropic filtering 16x (samplers made from now on)`;
  - `display: the window moved to another monitor`;
  - `display: picture stretched to the window`;
  - `settings       menu: display_mode -> ...`, `card memory: streamed textures N levels below the title's choice`.

### Pendente

- Tela cheia exclusiva: o larp só faz sem borda. O `LARP_DISPLAY_MODE=fullscreen` também vira sem borda.
- Resoluções fora das 5 do título: o título as troca por uma da lista dele ao iniciar.
- A anisotropia não alcança os samplers estáticos das assinaturas raiz (`pipeline/host.rs`). Ela vale para os
  samplers criados depois da troca; a partir do início, vale para todos.
