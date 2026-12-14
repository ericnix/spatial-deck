#!/usr/bin/env bash
# Instala a sessão "Spatial Deck" no seletor de sessões do login.
#
# Cria, no espaço do usuário (sem sudo):
#   ~/.local/bin/spatial-deck-session            wrapper (caminho sem espaços)
#   ~/.local/share/wayland-sessions/spatial-deck.desktop
#
# ~/.local/share já faz parte de XDG_DATA_DIRS neste sistema, então o greeter
# (Plasma Login) enxerga a sessão. Se o seu greeter só olhar /usr/share, rode o
# comando com sudo que o script imprime no final.
set -euo pipefail

RAIZ="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WRAPPER="$HOME/.local/bin/spatial-deck-session"
DESKTOP="$HOME/.local/share/wayland-sessions/spatial-deck.desktop"
ALVO_SISTEMA="/usr/share/wayland-sessions/spatial-deck.desktop"

mkdir -p "$(dirname "$WRAPPER")" "$(dirname "$DESKTOP")"

cat > "$WRAPPER" <<EOF
#!/usr/bin/env bash
# Gerado por session/install-session.sh — chama o lançador do repositório.
exec "$RAIZ/session/spatial-deck-session" "\$@"
EOF
chmod +x "$WRAPPER"

sed "s|@WRAPPER@|$WRAPPER|" "$RAIZ/session/spatial-deck.desktop.in" > "$DESKTOP"
chmod 644 "$DESKTOP"

if command -v desktop-file-validate >/dev/null 2>&1; then
	# `DesktopNames` é a convenção das sessões Wayland (plasma/mango usam),
	# mas o validador antigo a trata como chave fora do padrão.
	erros="$(desktop-file-validate "$DESKTOP" 2>&1 | grep -v 'DesktopNames' || true)"
	if [[ -z "$erros" ]]; then
		echo "entrada validada"
	else
		printf '%s\n' "$erros" >&2
	fi
fi

echo "instalado:"
echo "  $WRAPPER"
echo "  $DESKTOP"
echo
echo "Confira se o greeter lista a sessão. Se não listar, instale no sistema:"
echo "  sudo install -Dm644 \"$DESKTOP\" \"$ALVO_SISTEMA\""
