# Status do plano: shell completo (estilo Noctalia)

Referência: `/home/userx/.opencode/plan/spatial-deck-noctalia.md`
Atualizado ao final de cada etapa.

## Etapa 1 — Protocolos base no compositor — CONCLUÍDA

Entregue no compositor Rust (Smithay 0.7):

- **`wlr-layer-shell`** (`WlrLayerShellState` + `LayerMap` do Smithay)
  - superfícies ancoradas via `LayerMap::arrange`, configure inicial no
    primeiro commit, reposicionamento no resize da saída;
  - renderização por camada: `background`/`bottom` abaixo das janelas,
    `top`/`overlay` acima; nunca entram no pan/zoom do canvas;
  - ponteiro: hit-test em `overlay` e `top` antes das janelas;
  - teclado: layers `exclusive` recebem foco ao mapear; `on-demand` ao clique;
  - frame callbacks enviados para as layers.
- **`ext-foreign-toplevel-list`**: handle por janela (Wayland e X11) criado
  quando o id definitivo é atribuído; título/`app_id` atualizados em
  `title_changed`/`app_id_changed` (Wayland) e `property_notify` com
  `Title`/`Class` (X11); `closed` ao destruir. O shell (id 0) fica de fora.
- **`xdg-activation`**: `request_activation` foca a janela da superfície
  (tokens com mais de 10s são ignorados); `LaunchApp` cria token externo e
  injeta `XDG_ACTIVATION_TOKEN` no processo.

### Evidências de teste (17/11/2026)

- `cargo build --workspace` e `cargo test --workspace` verdes (15 + 20 testes).
- `wayland-info` no socket `spatial-deck`:
  `zwlr_layer_shell_v1` v4, `ext_foreign_toplevel_list_v1` v1,
  `xdg_activation_v1` v1.
- Cliente de teste `compositor/examples/layer_test.rs`:
  - imprime `CONFIGURED 260 120` e o retângulo azul aparece ancorado em
    top|left, abaixo da barra, acima do cartão do terminal (captura de tela);
  - `--toplevels` com `gtk3-demo` aberto no deck:
    `TOPLEVEL app_id="gtk3-demo" title="Application Class"` / `TOPLEVELS 1`.
- `LaunchApp` via socket Unix: processo recebeu
  `WAYLAND_DISPLAY=spatial-deck` e `XDG_ACTIVATION_TOKEN=...`.
- Log do compositor sem WARN/ERROR durante os testes.

### Limitações conhecidas / observações

- O chrome do shell (barra/HUD/deck) é desenhado por último e continua acima
  de layers `top`/`overlay`; quando a barra virar layer surface (etapa 4/7),
  o `ChromeRects` deve ser reduzido para não cobrir a barra.
- Popups de layer surface são renderizados, mas não recebem
  `xdg_popup.grab` próprio (menus de barras ainda não testados).
- Ativação xdg validada em nível de protocolo/global e no token do `LaunchApp`;
  o caminho `request_activation` → foco não foi exercitado por um cliente
  externo nesta etapa (código simples, coberto na etapa 5/7 quando a barra
  começar a ativar janelas).
- O exemplo de teste usa `wl_shm` e um arquivo temporário (sem `memfd`).
- Sem testes unitários novos nesta etapa: a geometria de ancoragem é
  responsabilidade do `LayerMap` do Smithay e foi validada com cliente real;
  não houve mensagem IPC nova para justificar round-trip serde.

## Etapa 2 — `shell-services` + daemon de notificações — CONCLUÍDA

- Crate `shell-services` (binário `spatial-deck-services`, tokio + zbus 6.3),
  membro do workspace.
- Barramento IPC com origem: `(u64, IpcMessage)`. Conexões Unix e WebSocket
  recebem mensagens das outras sem eco; o compositor publica com origem 0.
  Notificações são apenas roteadas pelo compositor.
- Servidor D-Bus `org.freedesktop.Notifications` em
  `/org/freedesktop/Notifications`: `Notify` (actions, urgency, icon,
  expire_timeout, replaces_id), `CloseNotification`, `GetCapabilities`,
  `GetServerInformation`; sinais `NotificationClosed` e `ActionInvoked`.
- Nome padrão ocupado pelo daemon da sessão → fallback
  `org.freedesktop.Notifications.SpatialDeck`; `SPATIAL_DECK_NOTIFY_REPLACE=1`
  tenta substituir. O processo nunca derruba o desktop.
- Histórico (limite 100) e DND persistidos em
  `~/.config/spatial-deck/notifications.json`.
- Expiração num tick de 250 ms; motivos 1 (expirada), 2 (descartada pela UI)
  e 3 (`CloseNotification`).
- IPC novo em `common/`: `Notification`, `NotificationClosed`,
  `NotificationAction`, `DndState`, `NotificationHistory`,
  `NotificationHistoryRequest` + testes de round-trip.
- `run-rust.sh` sobe e encerra o serviço; log em
  `/tmp/spatial-deck-services.log`; queda do serviço não encerra o desktop.

### Evidências de teste (17/11/2026)

- `cargo test --workspace` verde; 11 testes no `shell-services`, incluindo
  D-Bus real (`Notify` → mensagem IPC; `CloseNotification` →
  `NotificationClosed`).
- Desktop rodando: `gdbus Notify` no nome alternativo → cliente Unix recebeu
  `{"type":"notification","id":1,...}`.
- Expiração de 800 ms → `notification_closed` com `reason: 1`.
- `NotificationHistoryRequest` → `notification_history` + `dnd_state`; DND
  ligado → `dnd_state.active = true`.
- `dbus-run-session` + `notify-send` → daemon assumiu o nome padrão e o socket
  recebeu `{"type":"notification","id":3,"app_name":"notify-send",...}`.
- Log do desktop sem WARN/ERROR; o shell loga apenas o aviso esperado de nome
  D-Bus ocupado.

### Limitações

- O frontend ainda não desenha notificações (etapa 3); mensagens
  desconhecidas são ignoradas com segurança (`from_json` falha → return).
- Corpo com markup é repassado cru; sanitização é da etapa 3.
- Ações: `ActionInvoked` é emitido, mas o frontend ainda não tem botões.
- Duas instâncias (ex.: teste em `dbus-run-session`) compartilham o mesmo
  arquivo de histórico; não há lock.

## Etapa 3 — UI de notificações no frontend — CONCLUÍDA

- Popups no canto superior direito (app, título, corpo, hora, ações), com
  `expire_timeout` respeitado e **hover pausando** o prazo no shell e no
  daemon (`notification_hold`).
- Clique no corpo dispara a ação `default`; botões disparam a ação
  correspondente e fecham o popup com motivo 2; `×` dispensa.
- Críticas (`urgency = 2`) com borda vermelha e furando o DND.
- DND no HUD, estado sincronizado por `dnd_state` (não é toggle: o valor é o
  resultado, então reentrega é idempotente).
- Histórico ("Avisos") com app/título/corpo/hora/ações, contador no HUD,
  "Limpar" local e fechamento por clique fora ou pelo botão `×`.
- Histórico recebido por `notification_history` é **mesclado por id**, não
  substituído: corrige a corrida em que um anúncio do daemon chegava depois
  de notificações mais novas e apagava o histórico do shell.
- Com o painel aberto, novas notificações não abrem popup (ficariam atrás).
- Popups e painel entram em `ChromeRects` (cada popup com seu retângulo).
- Tema: `--danger` adicionado aos 5 temas; o resto usa as variáveis já
  existentes.

### Evidências de teste (17/11/2026)

- `cargo test --workspace` verde (18 + 20 + 12 testes).
- `./build-wasm.sh` sem erros.
- Capturas com `notify-send`/`gdbus` no desktop real:
  - normal, crítica (borda vermelha), ação ("Abrir log"), markup (`<b>` virou
    texto), expiração automática;
  - DND ligado: botão destacado, popup normal suprimido e crítica exibida;
  - DND desligado: popup volta;
  - tema Minimalista: popups claros coerentes com o papel milimetrado;
  - `gtk3-demo` posicionado sob os popups via `cluster_update`: o chrome do
    shell aparece **acima da janela real** (ChromeRects funcionando).

### Limitações

- Histórico é local: "Limpar" não apaga o arquivo do daemon; um novo
  `notification_history` pode trazer itens antigos de volta.
- Não há ícones de app nos popups (usa a inicial do nome); a rota
  `/icon/<nome>` fica para a etapa 5.
- Corpo não renderiza HTML por segurança (markup vira texto).
- Acentos/emoji dependem das fontes do WebKitGTK.

## Etapa 4 — Barra modular, relógio/calendário e regiões — CONCLUÍDA

- HUD reorganizado em três grupos (esquerda/centro/direita) com módulos
  movidos por `append_child`; config em `localStorage` (`spatial-deck.bar`)
  com slot por módulo, ordem (↑/↓) e relógio 12/24h.
- Painel **Barra** com um `<select>` por módulo (Esquerda/Centro/Direita/
  Oculto) e checkbox de 24h; reaplica e persiste a cada mudança.
- Tema virou módulo compacto: botão "Tema: …" abre a lista dos cinco chips.
- Relógio no centro (hora + data em pt-BR), ticker de 1 s; clique abre o
  calendário mensal com navegação ‹ › e o dia de hoje destacado.
- Regiões: `CanvasRegion` e mensagens `RegionList`, `RegionListRequest`,
  `SaveRegion`, `RegionSaved`, `GotoRegion`, `DeleteRegion` em `common/` com
  testes; `RegionStore` no `shell-services` persiste
  `~/.config/spatial-deck/regions.json`.
- Chips na barra com destaque da região ativa (distância do transform),
  salvar via input inline, excluir pelo `×`, atalhos `Ctrl+1..9` e animação
  de 250 ms (smoothstep) que o compositor acompanha a cada frame.
- Popovers (calendário, temas, configuração) entram em `ChromeRects` e usam
  `--popover-bg` opaco por tema.

### Evidências de teste (17/11/2026)

- `cargo test --workspace` verde (20 + 20 + 16).
- Barra visível em 1920 e 1280; relógio central, calendário de Novembro/2026
  com o dia 17 destacado; painel Barra com todos os módulos; menu de temas.
- Duas regiões salvas por IPC e persistidas no JSON; chips apareceram com a
  ativa destacada.
- `gtk3-demo` (duas janelas) movidas por `cluster_update`: `goto_region` para
  a região B levou o zoom a 60% e reposicionou as janelas reais; voltar para
  a região A restaurou 100% e as posições.
- Reinício do desktop: chips recarregados do JSON (persistência) e região
  ativa recalculada.

### Limitações

- A interação com os `<select>`/setas da configuração da barra não foi
  automatizada (sem injeção de clique no WebKit); o painel foi verificado
  visualmente e o caminho persistir→reaplicar é direto.
- Salvar região usa nome digitado no input inline; renomear não existe (exclui
  e salva de novo).
- Regiões não são sincronizadas entre duas instâncias do frontend além do
  broadcast normal.

## Etapa 5 — Bandeja (SNI) e mídia (MPRIS) — CONCLUÍDA

- `shell-services` ganhou `tray.rs` e `media.rs`.
- Bandeja: watcher próprio quando o nome está livre; caso contrário host do
  watcher da sessão (`RegisterStatusNotifierHost` + leitura de
  `RegisteredStatusNotifierItems`), sem disputar o nome.
- Itens consultados a cada 2 s (título, ícone, status, menu, `ItemIsMenu`) com
  timeout de 900 ms por item — um item morto não trava a lista.
- Menu dbusmenu: `AboutToShow` + `GetLayout` com layout tipado recursivo
  (`(ia{sv}av)` → `MenuLayout`), renderizado com submenus e separadores;
  clique chama `Event(id, "clicked")`. `Activate`/`SecondaryActivate` chamam o
  item com timeout.
- MPRIS: descoberta por `ListNames`, player com `Playing` preferido;
  `Metadata` (título, artistas; fallback para o nome do arquivo em
  `xesam:url`), `PlaybackStatus`, `CanGoNext/Previous`; comandos
  `PlayPause`/`Next`/`Previous`.
- IPC: `tray_update`, `tray_activate`, `tray_secondary_activate`,
  `tray_request`, `tray_menu_request`, `tray_menu`, `tray_menu_event`,
  `media_state`, `media_command`, `media_request` + testes.
- Frontend: módulos Bandeja e Mídia (novos na config da barra), ícones com
  fallback pela inicial, menu popover, botões de mídia e esmaecimento quando
  o player não suporta anterior/próximo.

### Evidências de teste (17/11/2026)

- `cargo test --workspace` verde (22 + 20 + 20).
- Bandeja: 3 itens reais do barramento apareceram na barra; menu do
  `xwaylandvideobridge` (`Reset Bridge`, `Quit`) renderizado via
  `tray_menu_request`; `tray_activate` em "Easy Effects" sem erro.
- Mídia: `cvlc --intf dummy --no-video` → módulo mostrou `my_video-1` e botão
  de pausa; `media_command play_pause` pausou o VLC e o botão virou play;
  ao fechar o VLC o módulo desapareceu sozinho.
- Primeiro `tray_update` chegava antes do WebSocket: resolvido com
  `tray_request`/`media_request` no `onopen`.
- Item morto no barramento travava o polling: resolvido com timeout por item.

### Limitações

- `IconPixmap` não é decodificado (usa `IconName`/`/icon/<nome>` ou a inicial).
- Menu: lê `GetLayout` inteiro, mas só interpreta `label`, `enabled`,
  `visible` e `type=separator`; estados de toggle e ícones de item não são
  mostrados.
- Em sessão compartilhada a bandeja mostra os itens do host (não só os do
  deck); é o comportamento esperado de um host do watcher.
- `ItemIsMenu` abre o menu no clique esquerdo; não há tooltip próprio
  (`ToolTip` do SNI ignorado).

## Correção — travamento ao abrir imagem — CONCLUÍDA

Sintoma: o desktop travava ao escolher uma imagem na ferramenta `I`.

Causas prováveis atacadas:

1. **Memória/histórico**: cada `<image>` carregava o data URL completo e cada
   um dos 60 snapshots do histórico serializava o SVG inteiro, duplicando
   todos os base64. Uma foto de 10 MB virava ~13 MB × 60.
   - Agora imagens acima de 600 KB são redimensionadas (maior lado 1600 px) e
     recomprimidas em JPEG (qualidade 0.85, caindo até caber em 1,6 MB);
     arquivos acima de 40 MB e formatos inválidos são recusados com aviso.
   - O histórico guarda só `data-image-id`; o base64 fica em `STATE.images` e
     é reidratado no desfazer/refazer.
2. **Portal do host**: o seletor podia abrir no portal do KDE, atrás da janela
   do deck (always-on-top) e bloquear a página. `run-rust.sh` agora exporta
   `GTK_USE_PORTAL=0`, forçando o diálogo GTK dentro do deck.
3. **Diálogo confundido com o shell**: qualquer janela do processo do shell
   era tratada como "janela do shell" (`is_shell_surface` por `app_id`), então
   o seletor ficava sem foco próprio. Agora só a primeira janela é adotada;
   janelas seguintes com a janela do shell como pai viram diálogo
   (`Z_DIALOG`, sem `pending.size` forçado, foco de teclado).

Validação: `cargo test --workspace` verde (22 + 20 + 20); compressão
verificada no WebKit com uma imagem sintética 3000×2000 (data URL válido de
572 KB, dentro do teto). O seletor em si depende de clique do usuário para
abrir (WebKit exige gesto), então a validação visual do diálogo ficou manual.

## Ajuste — janela redimensionável e camadas — CONCLUÍDO

- Janela aninhada redimensionável (mínimo 720×480). O compositor reconfigura
  a saída no resize; shell, deck e canvas acompanham. Validado alternando
  fullscreen 1920×1080 ↔ janela 1280×720 (log "saída redimensionada").
- Pilha explícita de janelas (fundo→topo). `raise_window`/`lower_window` por
  IPC, botões ▴/▾ na barra de cada cartão; foco também sobe a janela. Z
  bases: comuns 10.., maximizado 210, diálogo 220, shell 0.
- Imagens com camada `above`/`below` (padrão below). Botão de camadas no deck
  alterna as imagens selecionadas; imagens "acima" entram em `ChromeRects`
  (um retângulo por imagem, somando `data-tx/ty` do arrasto) e são
  redesenhadas sobre as janelas, com HUD/deck ainda por cima. Atualização
  durante pan/zoom limitada a ~8 Hz.
- Histórico, desfazer/refazer e compressão de imagens continuam valendo.

Limitação: o recorte da imagem "acima" vem da superfície do shell, então
transparência mostra o canvas (não a janela atrás).

## Ajuste — redimensionar imagens e painel de camadas — CONCLUÍDO

- **Alças de redimensionamento** nas imagens selecionadas (quatro cantos,
  proporção preservada, mínimo de 40 px). O deslocamento de arrasto é
  incorporado antes do resize e o histórico/recorte chrome são atualizados.
- **Painel "Camadas"** no deck, listando janelas reais (título + ▴/▾ via
  `raise_window`/`lower_window`) e imagens (camada atual, alternar
  acima/abaixo, reordenar entre imagens e selecionar pelo nome).
- Imagens "acima" selecionadas têm o recorte do chrome expandido em 10 px para
  que as alças continuem visíveis e clicáveis sobre janelas.
- Validado visualmente com duas imagens sintéticas (uma `abaixo`, uma `acima`),
  alças visíveis e painel com as duas linhas; `cargo test --workspace` verde.

## Ajuste — nota rápida — CONCLUÍDO

- Botão de nota no deck cria um cartão no centro da vista (cascata de 26 px).
- Corpo em `<textarea>` estilizado como os cartões; arrasto pela barra de
  título (clique na textarea não inicia arrasto/pan) e `×` remove.
- Notas entram em `STATE.cards` (ids a partir de 10000, sem colidir com
  janelas/diálogos), mas não são enviadas como janelas reais.
- Persistência em `localStorage` (`spatial-deck.notes`): posição, tamanho e
  texto; salva ao digitar, ao arrastar e ao remover; carregadas no boot.
- Validado: nota criada, texto exibido, arrastada (estado) e recarregada após
  reiniciar o desktop sem o gancho de teste.

## Ajuste — nota redimensionável e colorida — CONCLUÍDO

- Quatro alças por nota (cantos), com redimensionamento livre em coordenadas
  de mundo (mínimo 240×170), estado sincronizado com `STATE.cards` e
  persistido ao soltar.
- Botão de cor na barra da nota alterna entre padrão, amarelo, verde, azul e
  rosa; o texto e os detalhes da barra mudam para manter contraste.
- Cor salva em `spatial-deck.notes` (campo `color`, com default para notas
  antigas).
- Validado visualmente: nota amarela com alças nos quatro cantos e botão de
  cor.

## Etapa 6 — Rede, bateria, volume e brilho — CONCLUÍDA

- `shell-services/src/system.rs`: um laço de 1 s (rede/bateria a cada 3 s)
  com diffs para não spammar o IPC.
- Rede: NetworkManager no barramento de **sistema**; escolhe a conexão ativa de
  maior prioridade (wifi > ethernet/vpn > bridge), com força do Wi-Fi via
  `Device.Wireless.ActiveAccessPoint`.
- Bateria: UPower `DisplayDevice` (`IsPresent`, `Percentage`, `State`,
  `TimeToEmpty`); módulo oculto sem bateria.
- Volume: `wpctl` com fallback `pactl`; comandos up/down/mute/set.
- Brilho: `/sys/class/backlight` + `logind.SetBrightness` por
  `GetSessionByPID`; módulo oculto sem backlight.
- IPC: `network_state`, `battery_state`, `volume_state`, `brightness_state`,
  `volume_command`, `brightness_command`, `status_request` + testes.
- Frontend: quatro módulos compactos com ícones SVG (wifi por força, bateria
  com nível/carregando, volume com ondas/mudo, sol), clique na rede/bateria
  mostra toast, roda no volume/brilho; estado pedido com `status_request` no
  `onopen`.

### Evidências de teste (18/11/2026)

- `cargo test --workspace` verde (23 + 20 + 23), incluindo parsers de
  `wpctl`/`pactl` e classificação de tipos do NetworkManager.
- Ao vivo: `network_state` → Wi-Fi "Personal_B80" (88%); `battery_state`
  presente=false (desktop sem bateria); `volume_state` 65%; brilho
  indisponível (sem `/sys/class/backlight`).
- `volume_command` down → 65% e `wpctl get-volume` confirmou 0.65.
- Barra em 1920 mostra Wi-Fi e volume; bateria/brilho ocultos. Em < 1500 a
  marca some para abrir espaço.

### Limitações

- Sem bateria/backlight nesta máquina, esses módulos ficam ocultos (não há
  simulação no modo aninhado).
- Sliders e tiles do control center ficam para a etapa 7; aqui só barra.
- Força do Wi-Fi depende do `ActiveAccessPoint`; em alguns drivers pode vir 0.

## Correção — encerramento inesperado logo após subir — CONCLUÍDA

Sintoma: o compositor logava `encerrando compositor` 3–30 s depois de abrir e o
shell morria em seguida com `Error reading events from display: Pipe quebrado`.

Diagnóstico:

- Com `WAYLAND_DEBUG=1`, a última mensagem da conexão externa era
  `xdg_toplevel#30.close()`: o pedido vinha do KWin, não do deck.
- O compositor sozinho (sem shell nem serviços) também morria, então a shell não
  era a causa; um `foot` de controle ficou aberto normalmente.
- Havia **20 objetos `org.kde.kwin.Script`** de automações antigas ainda ativos
  no KWin. Parando todos
  (`busctl --user call org.kde.KWin /Scripting/ScriptN org.kde.kwin.Script stop`),
  o compositor isolado sobreviveu 88 s e o stack completo ficou estável.

Correção e prevenção:

- Scripts parados; automação de foco agora carrega, roda e **para** o script.
- O compositor passou a registrar o pedido de fechamento com posição do
  ponteiro/janela em foco e a separar `close_requested` de `pump_exit`.
- README ganhou a seção de diagnóstico com o comando para listar/parar scripts.

### Evidências (18/11/2026)

- Antes: mortes em 3,5 s, 5 s, 17 s, 29 s e 90 s, sempre com
  `xdg_toplevel.close()`.
- Depois: compositor isolado 88 s+; stack completo (compositor + shell +
  serviços) estável, com `network_state` (Wi-Fi "Personal_B80"),
  `volume_state` 65% e `battery_state`/`brightness_state` indisponíveis
  respondendo por `status_request`.

## Correção — botões de formatação da nota — CONCLUÍDA

Os botões **A−/A+/B/I** não faziam efeito: o cartão captura o ponteiro no
`pointerdown` para arrastar, e o `click` acabava entregue ao cartão — o listener
no `.window-card__bar` nunca disparava. O botão de cor e o de fechar já usavam
`pointerdown`; a formatação foi alinhada a eles (com `stop_propagation` para não
iniciar arrasto). A formatação continua salva em `localStorage` junto com a nota.

Aproveitado para dois ajustes de layout:

- A barra central deixou de ser `position: absolute` e virou item flex; com
  1280 px o módulo de mídia passava por cima de zoom/DND. A mídia some abaixo
  de 1500 px, mantendo o relógio centralizado.
- Se nenhuma nota estiver visível ao abrir (vista restaurada longe da nota), a
  vista é deslocada sem mudar o zoom até a nota mais próxima aparecer.

### Evidências (18/11/2026)

- `localStorage` (`spatial-deck.notes`) mostrava a nota "eee" com
  `font_size: 13.0`, `bold: false`, `italic: false` após os cliques — o handler
  não rodava.
- Depois da correção, `cargo test --workspace` verde e o desktop sobe com a
  nota visível em 100% e a barra sem sobreposição em 1280 px.

## Etapa 7 — Control center + OSD + settings — CONCLUÍDA

### (a) Gaveta + tiles funcionais

- Módulo de barra `control` (ícone de sliders) abre `#control-center`, ancorado
  à direita; fecha com `Esc`, × ou clique fora (listeners em fase de captura,
  para funcionar mesmo com o canvas parando a propagação).
- Tiles com estado real:
  - **Wi-Fi** — `WirelessEnabled`/`NetworkingEnabled` do NetworkManager,
    SSID e força; clique liga/desliga (`network_set_wifi`).
  - **Bluetooth** — `org.bluez.Adapter1.Powered`; sem adaptador o tile fica
    desabilitado (`bluetooth_state`/`bluetooth_set_enabled`).
  - **DND** — mesmo `DndState` da barra (persistido no `notifications.json`).
  - **Night light** — placeholder persistido; gamma fica para a etapa 11.
  - **Tema** — os cinco chips; grava `set_setting`.
  - **Energia** — `PowerProfiles` do tuned-ppd/power-profiles-daemon; clique
    cicla os perfis (`power_profile_state`/`power_profile_set`).
  - **Sessão** — placeholder até a etapa 8.
- O painel entra em `ChromeRects`, então fica acima das janelas e recebe
  cliques.

### (b) Sliders + OSD

- Sliders de volume (com mudo) e brilho mandam `volume_command`/
  `brightness_command` com `Set`; o de brilho desaparece sem backlight.
- `shell-services` emite `osd { kind, percent, muted }` a cada mudança de
  volume/brilho (o primeiro sample não anuncia; `Refresh` também não). O
  frontend mostra `#osd` por 1,6 s e reenvia `ChromeRects`.
- Teclas de mídia (`XF86Audio*`, `XF86MonBrightness*`) capturadas no
  compositor publicam os comandos; no aninhado dependem do foco da janela do
  deck (o WM hospedeiro pode interceptar).

### (c) Settings persistidos

- `shell-services/src/settings.rs`: `~/.config/spatial-deck/settings.json`
  com `theme`, `bar` e `night_light`; IPC `settings_request`, `settings_state`
  e `set_setting { key, value }`.
- O frontend pede `settings_request` no `onopen`, aplica o que vier, migra o
  layout antigo do `localStorage` quando a chave ainda é `null` e continua
  usando o `localStorage` como cache.
- `?theme=` mantém precedência sobre o arquivo (documentado).

### Evidências (18/11/2026)

A UI foi dirigida de verdade via AT-SPI (`pyatspi`), sem simular eventos:

- Clique em “Central de controle” abriu a gaveta; árvore expôs Wi-Fi
  “Personal_B80 · 88%”, Bluetooth “Sem adaptador”, DND “Desligado”, Night
  light “Em breve”, slider de volume, chips de tema e “Energia Economia”.
- DND: clique → “Silenciado” e `notifications.json` com `"dnd": true`;
  segundo clique voltou.
- Night light: clique → “Prévia” e `settings.json` `night_light: true`.
- Slider de volume: `currentValue = 42` → `wpctl` 0.42 e OSD visível
  (capturado em `spectacle`; o OSD menor na captura é o nativo do Plasma).
- Energia: clique → “Equilibrado” e PPD `ActiveProfile = balanced`; depois
  restaurado para `power-saver` via IPC.
- Wi-Fi: `network_set_wifi true` (idempotente) sem erro de permissão.
- Persistência: tema **Nord** + night light ligados; reinício sem `?theme=`
  restaurou “Tema: Nord” e “Night light Prévia”. Com `?theme=default` o tema
  voltou a Padrão mesmo com `theme: "nord"` no arquivo (precedência da URL).
  Configurações restauradas (tema Padrão, night light off, volume 65%,
  perfil Economia).
- `cargo test --workspace` verde e `cargo build --workspace` limpo.

### Limitações

- Bluetooth indisponível nesta máquina (unit do BlueZ não sobe): tile
  desabilitado; o caminho de escrita foi implementado mas não exercitado.
- Night light é só estado persistido até a etapa 11 (sem gamma).
- Slider de brilho oculto (sem `/sys/class/backlight`).
- Teclas de mídia: o WM hospedeiro pode consumi-las antes do deck.
- Testar Wi-Fi/Bluetooth de verdade (desligar) foi evitado para não derrubar a
  rede/sessão; validação ficou no caminho D-Bus idempotente e nos logs.

## Etapa 8 — Menu de sessão, perfis de energia e calculadora — CONCLUÍDA

### (a) logind + menu de sessão

- IPC: `session_action { action }` (`suspend`, `reboot`, `power_off`,
  `logout`, `lock`) e `toggle_session_menu` (atalho global).
- `shell-services/src/session.rs`: `Suspend`/`Reboot`/`PowerOff` chamam
  `org.freedesktop.login1.Manager` com `interactive=false`; `Logout` e `Lock`
  não vão ao logind. `SPATIAL_DECK_SESSION_DRYRUN=1` registra a chamada sem
  executá-la.
- Compositor: `Logout` marca `exit_requested` e encerra o laço; o
  `run-rust.sh` limpa shell/serviços. `Ctrl+Alt+S` publica
  `toggle_session_menu`.
- Frontend: modal `#session-menu` com Suspender/Reiniciar/Desligar/Sair do
  desktop/Bloquear; **confirmação** para reiniciar/desligar, `Esc`/clique fora
  fecham, e o painel entra em `ChromeRects`. O tile **Sessão** da central abre
  o mesmo modal.

### (b) Perfis de energia

Já entregue na etapa 7 e mantido: o tile **Energia** lê `PowerProfiles` do
tuned-ppd, mostra o perfil ativo traduzido (Economia/Equilibrado/Desempenho) e
cicla via `power_profile_set`.

### (c) Calculadora do launcher

- `frontend/src/calc.rs`: parser próprio (sem `eval`) com precedência correta,
  `+ - * / % ^`, parênteses, unário, potência associativa à direita e decimais
  com `.` ou `,`; recusa sintaxe inválida, divisão por zero e não finitos.
- Resultado aparece como primeiro item da busca (`= 8 2+2*3`); clique ou
  `Enter` copiam para a área de transferência (Clipboard API) com toast.
- Deep link `?q=...` abre o launcher filtrado (`%XX` decodificado, `+`
  literal).

### Evidências (19/11/2026)

- UI dirigida via AT-SPI: **Central → Sessão** abriu o modal com as cinco
  ações; **Reiniciar** mostrou a confirmação; **Confirmar** gerou no log
  `ação de sessão em dry-run action=Reboot method="Reboot"` (sem reiniciar).
- **Sair do desktop** encerrou só o deck: log
  `sair do desktop pedido pelo menu de sessão`, compositor/shell/serviços
  encerrados e a sessão hospedeira intacta.
- `toggle_session_menu` enviado pelo socket abriu o mesmo modal (caminho do
  `Ctrl+Alt+S`).
- Calculadora: `?q=2%2B2*3` abriu a gaveta com `= 8 2+2*3` como primeiro item;
  clique mostrou o toast `Resultado copiado: 8`.
- `run-rust.sh` sem `SPATIAL_DECK_THEME` respeitou o tema persistido (Nord).
- Testes: **25** (common) + **20** (compositor) + **3** (calc) + **28**
  (services) verdes; `cargo build --workspace` limpo.

### Limitações

- `Suspend`, `Reboot` e `PowerOff` **não** foram executados de verdade (risco
  para a máquina); a validação foi com `SPATIAL_DECK_SESSION_DRYRUN=1`, que usa
  o mesmo caminho até a chamada D-Bus.
- `Lock` segue desabilitado até a etapa 9.
- `Ctrl+Alt+S` depende do foco da janela do deck no modo aninhado (o WM
  hospedeiro pode capturar antes).
- A cópia do resultado usa a área de transferência do compositor aninhado;
  não é a mesma do host.

## Etapa 9 — Lock screen + idle + autenticação — CONCLUÍDA

### (a) Bloqueio no compositor + superfície

- Estado `locked` no compositor: só o shell é desenhado (janelas, layers,
  chrome e bordas minimalistas são pulados) e teclado/ponteiro vão para o
  shell (campo de senha). `window_id_under` fica `None` e todos os atalhos são
  ignorados enquanto bloqueado.
- Foco de teclado anterior é salvo em `lock_focus` e restaurado no
  desbloqueio; `LockState { locked }` é publicado no barramento.
- Saída de emergência: um `CloseRequested` do host com a tela bloqueada
  encerra o desktop (documentado na UI e no README).
- **Desvio documentado**: o `ext-session-lock-v1` do Smithay 0.7 não é usado
  porque o shell GTK/WebKit não cria lock surfaces. Foi usado o fallback (b) do
  plano (input inhibitor manual), válido apenas dentro do desktop aninhado.

### (b) Autenticação + UI

- `shell-services/src/auth.rs`: `unix_chkpwd` (helper setuid do `pam_unix`)
  via stdin terminado em NUL; sem root, sem `/etc/pam.d` novo e sem
  `pam_faillock` (errar a senha não bloqueia a conta do host). Backoff
  1→2→4→8→16→30 s; senha nunca logada.
- IPC `unlock_attempt { password }` / `unlock_result { ok, message }` e
  `session_action { unlock }` após sucesso.
- UI: relógio grande, data, campo de senha, botão com estado "Verificando…",
  erro em vermelho, `Esc` bloqueado. O overlay cobre o viewport e a classe
  `data-locked` esconde HUD, deck, painéis, OSD e toasts.

### (c) Idle + settings

- `lock_after_minutes` no `settings.json` (0 = desligado) e no
  `settings_state`; o compositor conta a inatividade e bloqueia.
- Central de controle ganhou a linha **Bloqueio automático**, que alterna
  0/1/5/10/15 min e persiste via `set_setting`.
- Desbloquear reinicia `last_activity` (corrigido: sem isso o idle bloqueava
  de novo imediatamente).

### Evidências (19/11/2026)

- Bloqueio pelo menu de sessão: log `tela bloqueada`; captura mostrou só o
  relógio, o formulário e o fundo do tema — janelas e barra ocultas.
- `unlock_result ok=false` mostrou a mensagem em vermelho; `ok=true` fez o
  frontend enviar `session_action unlock` e o compositor logou
  `tela desbloqueada` (janelas/barra voltaram).
- Autenticação real via `unlock_attempt` com senha errada: dois
  `unlock_result ok=false` com "Nova tentativa em 1 s"/"2 s" e logs
  `senha de desbloqueio incorreta` (sem a senha); tentativa imediata seguinte
  devolveu `Aguarde 7 s antes de tentar de novo.`
- Idle: `lock-after = 1` levou a `bloqueio por inatividade minutes=1` e à tela
  de bloqueio; após desbloquear, ficou 6 s sem re-bloquear (fix validado).
- `lock_after_minutes` gravado/restaurado no `settings.json` e resetado para 0.
- Testes: **25** (common) + **20** (compositor) + **3** (calc) + **30**
  (services) verdes; `cargo build --workspace` limpo.

### Limitações

- Sem `ext-session-lock-v1` real (fallback manual documentado); o bloqueio não
  protege contra a sessão hospedeira.
- Autenticação usa `unix_chkpwd` em vez de um stack PAM dedicado
  (`/etc/pam.d/spatial-deck` exigiria sudo); funciona para o usuário atual.
- O agente não conhece a senha do usuário: o caminho de senha **correta** foi
  validado simulando `unlock_result ok=true`; a verificação real foi testada
  com senha errada (helper + backoff). O usuário deve testar a senha correta.
- `Esc` não desbloqueia por design; a saída sem senha é fechar a janela do deck
  no host.

## Etapa 10 — Wallpaper picker no canvas — CONCLUÍDA

### Entregue

- **Camadas de fundo**: `#wallpaper-cover` (fixo na tela) e
  `#wallpaper-world` (dentro do mundo, com a mesma transform do canvas em
  `apply_transform`), com fade de 300 ms.
- **Três modos**: `cover`, `tile` (telha de 420 px em retângulo de 16000 px)
  e `world` (imagem ancorada num retângulo calculado na aplicação).
- **Galeria + cache**: compositor guarda em
  `~/.cache/spatial-deck/wallpapers/` (hash FNV-1a, teto 16 MB, 12 arquivos)
  e serve em `GET /wallpaper/<arquivo>` com `Cache-Control`.
- **IPC**: `set_wallpaper`, `apply_wallpaper`, `clear_wallpaper`,
  `wallpaper_request`, `wallpaper_state`, `wallpaper_gallery` + testes.
- **Persistência**: chave `wallpaper` no `settings.json` (url, modo,
  geometria), restaurada na abertura.
- **UI**: painel "Papel de parede" na central de controle (modos, seletor de
  arquivos com redução para 2560 px, "Usar padrão do tema", galeria).
- **Nota no README** (seção "Papel de parede") e 4 capturas atuais em
  `docs/screenshots/rust-*.png` (canvas, central de controle, wallpaper,
  bloqueio).

### Bug encontrado e corrigido na validação

O fade usava `setTimeout(…, 20)` para voltar a `opacity: 1`. Quando o
wallpaper era aplicado **logo na carga da página** (via `settings_state`), o
timer não completava e a camada ficava permanentemente invisível
(`opacity: 0` — confirmado por sonda no `localStorage`). Trocado por animação
CSS (`wallpaper-fade`), que não depende de JS.

### Evidências (08/12/2026)

- **Reinício**: `settings.json` preservado antes/depois (url, modo e
  geometria) e, após o fix, o wallpaper renderiza no boot (magenta medido
  427×397 na captura).
- **Transição de tema**: com wallpaper ativo, `minimalist`, `nord` e
  `default` mantiveram a imagem (mesma caixa 427×397 nos três).
- **Limpeza**: `clear_wallpaper` → sem imagem na captura e `wallpaper: null`
  no settings.
- **Pan/zoom no modo mundo**: retângulo de teste medido antes/depois —
  `x` previsto 711 = medido 711; com `scale 1.5 / offset (-1400,-420)` a
  faixa prevista 0..307 ≈ medida 5..300 (a diferença é o toolbar/cartões
  cobrindo). A camada recebe a mesma transform que o `#world`.
- **HTTP**: `GET /wallpaper/<hash>` devolve 200, `image/jpeg` e os bytes
  exatos do arquivo local.
- **Cache**: 4 arquivos no diretório (limite 12).
- `cargo test --workspace`: **26** (common) + **23** (compositor) + **3**
  (frontend/calc) + **30** (services) verdes; `cargo build --workspace` limpo.

### Limitações

- O seletor de arquivos nativo não pôde ser automatizado (só o caminho IPC);
  validação manual pendente de quem usa a UI.
- As capturas antigas de `docs/screenshots/` (implementação C) foram mantidas
  como histórico; as atuais usam prefixo `rust-`.

## Etapa 11 — Screencopy, night light, docs finais — CONCLUÍDA

### (a) Screenshot — CONCLUÍDO

- **IPC**: `screenshot_request { path }` (vazio = o compositor escolhe em
  `~/Pictures`) e `screenshot_saved { path, ok }` + toast no frontend.
- **Captura**: `ExportMem::copy_framebuffer` (Fourcc `Xbgr8888`) +
  `map_texture`, com cópia para RGBA e inversão de linhas; gravação em thread
  separada com o crate `png` (já no cache do cargo).
- **Bug corrigido**: `map_texture` chama `eglMakeCurrent()` **sem surface** e
  desvinculava a janela → `eglSwapBuffers` falhava com `EGL_BAD_SURFACE` e o
  compositor caía. Corrigido religando a surface com um frame vazio antes do
  `submit`.
- **Orientação validada** por comparação pixel a pixel contra uma captura do
  host: só a inversão de linhas dá RMSE ≈1,5% (inverter colunas/rotacionar 180°
  ficam em 14–18% e falham no pareamento).
- **Tecla `Print`** no compositor publica a captura; tool
  `tools/spatial-deck-shot` (novo crate no workspace) imprime o caminho.
- **Pendência registrada**: `wlr-screencopy-unstable-v1` não existe no Smithay
  0.7 → `grim`/`wf-recorder`/`padrao-shot` não funcionam contra este
  compositor; implementação manual do protocolo ficaria grande demais.

### (b) Night light — CONCLUÍDO

- **Efeito**: filtro CSS quente (`sepia/saturate/hue-rotate/brightness`) em
  `html[data-night="1"] body > *`. Aplicado nos elementos de topo porque em
  `html` o WebKit ignora o filtro e em `body` criaria um containing block que
  quebraria os `position: fixed`.
- **Sem gamma no aninhado**: o Smithay 0.7 não expõe `zwlr-gamma-control`, então
  não há rampa de gamma; a limitação está no título do tile e na nota do painel
  ("simulado no modo aninhado"). Janelas reais (superfícies do compositor)
  ficam de fora do filtro.
- **Tile liga de verdade**: `apply_night_light` seta o atributo, persiste em
  `night_light` e o render do tile mostra `ligado`/`desligado`.
- **Agendamento simples**: `night_auto` + janela `night_on`/`night_off`
  (`HH:MM`, validado no serviço) em `SettingsState` (com `#[serde(default)]`
  para mensagens antigas). Painel "Horário do night light" na central com
  checkbox e dois `<input type="time">`; o compositor... não — o **frontend**
  reavalia a cada 60 s (`setInterval`) e na chegada dos settings. Janela que
  atravessa a meia-noite (19:00→07:00) fica ligada fora do intervalo normal.
  Clique manual no tile desliga o agendamento (o manual manda).
- **Lógica testada no host** em `frontend/src/night.rs` (7 testes): parsing de
  `HH:MM` e janelas no mesmo dia, cruzando meia-noite e vazia.
- **Validação ao vivo**: janela `00:00–23:59` → liga no restart; `19:00–07:00`
  → desliga; clique manual → liga e zera `night_auto`. Os campos de horário
  não puderam ser digitados via AT-SPI (sem injeção de teclas) — o estado é
  persistido e reavaliado corretamente.

### Limitação conhecida (pré-existente)

Com a janela do deck atrás de outras, o loop principal do compositor trava no
swap (validado com um deck limpo: um `session_action lock` não recebe resposta
em 10 s; com o deck visível, responde em milissegundos). Por isso o
`spatial-deck-shot` pode dar timeout quando o deck está oculto — o tool avisa
para trazer a janela para frente.

### (c) Docs + revisão — CONCLUÍDO

- **README**: nova seção "Screenshot da saída" (tool, tecla `Print`,
  limitação do deck oculto), tabela "Atalhos do teclado" com as 14
  combinações reais do compositor (incluindo as variantes `Ctrl` para o WM
  hospedeiro), exemplos IPC novos (`set_setting` de agendamento,
  `screenshot_request`/`screenshot_saved` e o `settings_state` completo),
  chaves de settings, linha do `tools/spatial-deck-shot` na tabela do
  workspace, teste do `frontend` na contagem e um bloco "Limitações do modo
  aninhado" em Observações.
- **Tecla `Print` implementada** (faltava: só o caminho IPC existia) — pede a
  captura pelo mesmo `pending_screenshot` do IPC.
- **`cargo test --workspace`**: 86 testes verdes (26 common + 23 compositor +
  7 frontend + 30 shell-services).
- **`cargo clippy` indisponível** neste ambiente (`no such command: clippy`);
  a compilação está sem erros e com os warnings já tratados nas etapas.
- **Smoke test final** (08/12/2026, desktop reiniciado limpo):

  | Verificação | Resultado |
  | --- | --- |
  | `cargo test --workspace` | 86 testes, 0 falhas |
  | `spatial-deck-shot /tmp/opencode/final.png` | exit 0, PNG válido |
  | Central de controle abre com night light + horário | OK |
  | Painel de agendamento (checkbox + `de`/`até`) | OK |
  | Temas do canvas na central | OK |
  | Galeria de papel de parede abre/fecha | OK |
  | Menu de sessão abre (suspender/reiniciar/desligar/sair) e fecha | OK |
  | Night light alterna e persiste (True → False → True) | OK |
  | Visão geral alterna pelo botão do HUD | OK |
  | Compositor vivo, log sem erros, screenshot registrado | OK |

  O estado final do `settings.json` foi devoluto ao da entrada da etapa
  (`night_light: false`, `night_auto: false`, tema `minimalist`).

## Sessão própria no login (gamescope)

- `compositor`: `SPATIAL_DECK_FULLSCREEN=1` faz a janela do winit pedir tela
  cheia (`Fullscreen::Borderless`), usada pelo lançador da sessão.
- `session/spatial-deck-session`: lançador (compositor + shell + serviços,
  limpeza de socket/porta e encerramento em cascata).
- `session/spatial-deck.desktop.in` + `session/install-session.sh`: entrada
  `Spatial Deck` em `~/.local/share/wayland-sessions/` com wrapper em
  `~/.local/bin` (o caminho do repositório tem espaços e não pode ir cru no
  `Exec`).
- Exec instalado: `gamescope --backend=drm --expose-wayland
  --force-windows-fullscreen -- ~/.local/bin/spatial-deck-session`; o gamescope
  é quem toma DRM/seat/entrada e o deck desenha em tela cheia.
- **Validado aninhado** (gamescope `--backend=wayland` 1280×720 dentro do KDE):
  compositor, shell, tema Mondrian e captura funcionaram. O caminho
  `--backend=drm` não foi executado para não encerrar a sessão do usuário; a
  alternativa de voltar ao Plasma no login permanece.
- **O greeter não listou a sessão do diretório do usuário**: o plasmalogin
  roda como **root** (verificado em `ps`), então só enxerga
  `/usr/share/wayland-sessions` (onde estão `plasma.desktop` e `mango.desktop`).
  Instalação no sistema exige sudo (sem senha no ambiente) — criado
  `session/install-session-system.sh` para o usuário rodar um comando só.

## Pendências registradas (fora do escopo do plano)

Todas **resolvidas** na sessão de revisão (screencopy, gamma, loop travado,
injeção de teclas e clippy). Estado atual: suíte com **95 testes**
(30 common + 28 compositor + 7 frontend + 30 shell-services),
`cargo clippy --workspace --all-targets` limpo e smoke test completo.

1. ~~**`wlr-screencopy-unstable-v1`**~~ — **RESOLVIDO**: protocolo
   implementado à mão (`compositor/protocols/*.xml` + `wayland-scanner` +
   `compositor/src/screencopy.rs`), anunciando v1 com buffer `wl_shm`
   `XRGB8888`. Validado com o `grim` instalado: saída inteira com RMSE 0,3%
   contra o screenshot próprio e região com RMSE **0**; com a janela
   minimizada responde `failed` em 0,17 s (não trava). `wf-recorder` não está
   instalado aqui — a gravação de tela continua fora do escopo, mas o caminho
   shm é o mesmo.
2. ~~**Gamma real do night light**~~ — **RESOLVIDO**: o
   `wlr-gamma-control-unstable-v1` foi implementado como no screencopy
   (XML vendored + `wayland-scanner`, `compositor/src/gamma.rs`) e a rampa é
   aplicada **na GPU** no frame composto (`compositor/src/gamma_gl.rs`):
   cópia do back buffer para uma textura + quad de tela cheia com shader que
   busca cada canal na LUT. O night light do deck usa a mesma rampa (~4500K),
   então o efeito vale para **todas** as janelas — era a limitação do filtro
   CSS, que só tingia o shell. Um controlador externo por saída (o segundo
   recebe `failed`) e as capturas aplicam a rampa na CPU para mostrar o que
   está na tela.
   - Primeira versão lia o framebuffer na CPU: **78% de CPU** com o night
     light ligado. Com o passe na GPU: **4,4% vs 3,5%** sem gamma (~1% a mais).
   - Armadilha encontrada: `EGLContext::make_current()` do Smithay usa
     `NO_SURFACE` (a mesma do `map_texture`), então o `with_context` desvincula
     a janela — por isso o contexto glow é guardado no passe e a criação dos
     recursos religa a surface com um frame vazio.
   - **Bug reportado na validação**: o efeito saía só numa parte do canvas
     porque o passe era criado uma única vez com o tamanho da janela da
     época. Corrigido passando `width`/`height` atuais a cada frame (medição
     depois do resize: **99% da largura e 95% da altura** cobertas, antes
     parcial).
3. ~~**Loop principal trava com a janela do deck oculta**~~ — **RESOLVIDO**:
   o render passou a ser guiado pelo `RedrawRequested` do winit (que só chega
   com o frame callback pedido no `submit`). Com a janela oculta o loop não
   renderiza, não chama `eglSwapBuffers` e continua atendendo IPC.
   Medido com A/B: antes `overview_state` não chegava em 5 s; agora responde
   em 0,00 s, com CPU 3,4% visível / 0,5% minimizado (antes 3,8% / 0,0%).
   Captura com a janela oculta responde na hora com `ok: false` + toast.
4. ~~**Sem injeção de teclas**~~ — **RESOLVIDO**: `tools/uinput-key.py`
   cria um teclado virtual em `/dev/uinput` (userx está no grupo `uinput`) e
   injeta teclas/acordes reais na sessão. Com isso:
   - o caminho do screenshot foi validado por tecla de verdade — a `Print`
     chega ao KWin (que abre o Spectacle), então o atalho interno virou
     `Ctrl+Alt+P`, testado ponta a ponta (captura gravada em `~/Imágenes/`);
   - a digitação no shell passou a funcionar: **bug real corrigido**, o shell
     nunca recebia foco de teclado (só após um clique no canvas); agora ele
     recebe o foco ao ser adotado e o recebe de volta quando a última janela
     fecha;
   - os campos de horário do agendamento foram digitados de verdade
     (`night_on` 19:00 → 01:00 → 03:00 em `settings.json`). Correções
     relacionadas: o render da central não regrava o campo enquanto ele está
     em edição, e a persistência acontece no evento `input` (não só no
     `change` do blur).
5. ~~**`cargo clippy`**~~ — **RESOLVIDO**: o toolchain do sistema Fedora não
   traz clippy nem rustfmt e não há sudo; instalado **rustup no espaço do
   usuário** (`~/.rustup`, `~/.cargo/bin`, sem tocar em `/usr`) com o
   componente clippy. `cargo clippy --workspace --all-targets` roda **limpo**
   após corrigir os 17 avisos (aliases de tipo, `as_chunks`, `sort_by_key`,
   blocos idênticos, `OwnedValue`→`OwnedVariant` e a dependência `common` do
   frontend marcada como falso positivo — só é usada no alvo wasm32).

## Aprimoramento posterior — tema Mondrian

- Adicionado `CanvasTheme::Mondrian` ao IPC/serde e ao seletor do HUD e da
  central de controle. O fundo usa papel marfim, divisões pretas e blocos
  geométricos vermelhos, amarelos e azuis; tokens `--mondrian-*` compartilhados
  entre o canvas e as barras.
- Composição: cada bloco de cor ocupa **uma única célula** da grade (o azul
  estava preenchendo uma área 2×2 e as linhas pretas o cortavam em quatro
  retângulos; agora é um bloco único no canto direito).
- Cada janela real aberta recebe um slot de cor estável. O alocador evita
  reutilizar RGBs ainda em uso, percorre variações claras/escuras das três
  primárias e libera a cor ao fechar a janela. A tinta da barra escolhe preto
  ou branco para manter contraste.
- O botão **Aplicações** recebeu mais recuo da borda inclinada: 36–48 px em
  desktop e 24–36 px em viewport estreita; o gutter da gaveta aberta continua
  alinhado ao trapézio.
- **Bug de cor nas capturas**: `spatial-deck-shot` e `grim` saíam com R e B
  trocados. O readback do GL chega em ordem R,G,B,X e o código convertia como
  se fosse B,G,R,X; comparando com uma captura do host (papel `#f4f1e8`)
  ficou evidente. Corrigido em `capture_rgba` (as capturas agora batem com a
  tela; o grim herda a correção).
- **Landing page**: `site/index.html` ganhou o tema Mondrian nas quatro
  línguas (seis temas, barras de título por janela) e uma captura real com
  legenda; publicado no GitHub Pages (branch `gh-pages`) e no Cloudflare
  Pages. `docs/screenshots/tema-mondrian.png` guarda a mesma captura.
- Validação: tema e barras vistos em captura do host; quatro janelas de teste
  confirmaram vermelho/amarelo/azul e uma variação de tom. Testes `common`,
  `compositor`, `frontend` e `shell-services` passaram serializados: **95/95**.
  `dbus::tests::capabilities_and_information` falhou uma vez com `UnexpectedEof`
  durante execução paralela, mas passou isolado e na suíte serial. WASM build
  e clippy do workspace passaram.

## Cursor do ponteiro (sessão própria)

- O compositor não desenhava cursor (`cursor_image` era no-op); no modo
  aninhado o host desenhava. Na sessão gamescope/DRM não havia ponteiro.
- Implementado cursor por software em `draw_pointer`: superfície de cursor do
  cliente foco (`CursorImageStatus::Surface`) ou seta padrão 13×19
  (`MemoryRenderBuffer`), desenhado após o readback (fora das capturas) e antes
  do gamma; `set_cursor_visible(false)` esconde o cursor do host.
- Validado no KDE aninhado: crosshair sobre o canvas e mão (grab) sobre o
  cartão, posição acompanhando o ponteiro (workspace.cursorPos), e
  `spatial-deck-shot` sem cursor.
