#!/usr/bin/env bash
# Instala a entrada da sessão no diretório do sistema (visível ao greeter,
# que roda como root). Precisa de sudo.
#
# Rode antes: ./session/install-session.sh   (gera o .desktop no usuário)
# Depois:     ./session/install-session-system.sh
set -euo pipefail

DESKTOP_USUARIO="$HOME/.local/share/wayland-sessions/spatial-deck.desktop"
ALVO="/usr/share/wayland-sessions/spatial-deck.desktop"

if [[ ! -f "$DESKTOP_USUARIO" ]]; then
	echo "entrada do usuário ausente; rode antes: ./session/install-session.sh" >&2
	exit 1
fi

sudo install -Dm644 "$DESKTOP_USUARIO" "$ALVO"
echo "instalado em $ALVO"
ls -l /usr/share/wayland-sessions/
echo
echo "Saia da sessão e escolha 'Spatial Deck' no login."
