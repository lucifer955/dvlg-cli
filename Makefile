PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
BIN := target/release/dvlg

.PHONY: build install uninstall test

build:
	cargo build --release --locked

test:
	cargo test --locked

# Run `make` first as your user, then `sudo make install`, so cargo never runs as root.
install:
	@test -x $(BIN) || { echo "Run 'make' first (without sudo)."; exit 1; }
	install -Dm755 $(BIN) $(DESTDIR)$(BINDIR)/dvlg
	$(BIN) completions bash > dvlg.bash
	$(BIN) completions zsh > _dvlg
	$(BIN) completions fish > dvlg.fish
	install -Dm644 dvlg.bash $(DESTDIR)$(DATADIR)/bash-completion/completions/dvlg
	install -Dm644 _dvlg $(DESTDIR)$(DATADIR)/zsh/site-functions/_dvlg
	install -Dm644 dvlg.fish $(DESTDIR)$(DATADIR)/fish/vendor_completions.d/dvlg.fish
	rm -f dvlg.bash _dvlg dvlg.fish

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/dvlg
	rm -f $(DESTDIR)$(DATADIR)/bash-completion/completions/dvlg
	rm -f $(DESTDIR)$(DATADIR)/zsh/site-functions/_dvlg
	rm -f $(DESTDIR)$(DATADIR)/fish/vendor_completions.d/dvlg.fish
