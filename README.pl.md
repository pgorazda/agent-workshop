# Agent Workshop

[![CI](https://github.com/pgorazda/agent-workshop/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/pgorazda/agent-workshop/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/pgorazda/agent-workshop?include_prereleases&sort=semver)](https://github.com/pgorazda/agent-workshop/releases/latest)
[![Web demo](https://github.com/pgorazda/agent-workshop/actions/workflows/pages.yml/badge.svg)](https://pgorazda.github.io/agent-workshop/)
[![Code: MIT](https://img.shields.io/badge/code-MIT-blue)](LICENSE)
[![Godot 4.7](https://img.shields.io/badge/Godot-4.7-478cbf?logo=godotengine&logoColor=white)](godot/README.md)

> To jest tłumaczenie pliku [README.md](README.md). Jeśli wersje się różnią, obowiązuje wersja angielska. Dokumenty w `docs/` i plik `CONTRIBUTING.md` są tylko po angielsku.

Obserwuj, jak agenci programistyczni AI pracują jako pingwiny w pikselartowym warsztacie.

**▶ [Wypróbuj w przeglądarce](https://pgorazda.github.io/agent-workshop/)**: zmyślone sceny demo, bez pobierania i bez agenta.

![Aplikacja Godot: agent myśli, używa kuźni z pomocnikiem, czeka na zgodę i kończy turę](docs/images/agent-workshop.gif)

Aktywność agenta (wywołania narzędzi, subagenci, prośby o zgodę, błędy) zamienia się w mały strumień zdarzeń. Lokalny program, **pośrednik** (bridge), przekazuje go do **aplikacji**. Tam pingwin chodzi między stanowiskami warsztatu i przy każdym używa innego narzędzia. Obsługiwani są Claude Code, OpenCode, Pi i Hermes Agent.

Ten projekt powstał głównie dla zabawy. To sposób, by oglądać pracę agentów, a nie narzędzie do monitoringu.

**Agent Workshop** to niezależny projekt. Nie jest tworzony, popierany ani sponsorowany przez twórców Claude Code, OpenCode, Pi ani Hermes Agent. Te nazwy należą do ich właścicieli i służą tylko do wskazania, z którymi agentami projekt współpracuje.

## Wybierz swoją drogę

| Chcę... | Idź do |
|---|---|
| Zobaczyć aplikację bez konfiguracji | [Wypróbuj aplikację](#wypróbuj-aplikację) |
| Obserwować własnego agenta | [Obserwuj prawdziwego agenta](#obserwuj-prawdziwego-agenta) |
| Zbudować ze źródeł lub zmieniać kod | [Budowanie i rozwój](#budowanie-i-rozwój) |

## Wypróbuj aplikację

Bez pobierania: [obejrzyj sceny demo w przeglądarce](https://pgorazda.github.io/agent-workshop/).

1. Pobierz aplikację dla swojego systemu z [najnowszego wydania](https://github.com/pgorazda/agent-workshop/releases/latest) (`agent-workshop-<wersja>-<system>`) i rozpakuj ją.
2. Uruchom ją. Aplikacje nie są podpisane: na macOS kliknij ją prawym przyciskiem i wybierz Otwórz, w Windows w SmartScreen wybierz "Więcej informacji", a potem "Uruchom mimo to".
3. Naciśnij **D** i wybierz scenę. Każda scena to zmyślona sesja, która gra bez pośrednika i bez agenta.

## Obserwuj prawdziwego agenta

Potrzebujesz aplikacji (patrz wyżej), pośrednika i małego forwardera dla swojego agenta.

**1. Uruchom pośrednika.** Pobierz `agent-workshop-bridge-<wersja>-<system>` z tego samego wydania, rozpakuj i uruchom:

```bash
./agent-workshop-bridge serve        # nasłuchuje na http://127.0.0.1:8787
```

Na macOS po rozpakowaniu uruchom raz `xattr -d com.apple.quarantine agent-workshop-bridge`. Pośrednik nie wymaga Node ani innego środowiska uruchomieniowego. Nasłuchuje tylko na `127.0.0.1` i niczego nie zapisuje.

**2. Uruchom aplikację.** Połączy się z pośrednikiem sama. Aby aplikacja uruchamiała pośrednika za Ciebie, wystartuj ją z `--start-bridge` (program pośrednika musi leżeć obok aplikacji albo być w `PATH`).

**3. Podłącz agenta.** Wybierz go w [docs/adapters.md](docs/adapters.md): Claude Code (hooki), OpenCode (wtyczka), Pi (rozszerzenie albo potok JSON) lub Hermes Agent (skrypt hooka). Każdy wymaga skopiowania jednego pliku albo scalenia jednej konfiguracji.

Aby wypróbować aplikację w tym repozytorium, pomiń krok 3 i uruchom Claude Code, OpenCode lub Pi z głównego folderu repozytorium. Hooki Claude Code (`.claude/settings.json`), wtyczka OpenCode (`.opencode/plugins/arena.js`) i rozszerzenie Pi (`.pi/extensions/arena.ts`) są już zainstalowane w tym folderze. Jeśli agent zapyta, oznacz projekt jako zaufany.

Agent może działać na innym komputerze, na przykład przez SSH: zobacz [docs/deployments.md](docs/deployments.md) (po angielsku): jeden komputer, wspólny pośrednik, agent zdalny, ekran zespołu i kontener.

Nie masz agenta pod ręką? Odtwórz nagraną sesję, przy działającej aplikacji:

```bash
./agent-workshop-bridge replay schema/examples/claude-code-transcript.jsonl --speed 4
```

**Co opuszcza Twój komputer?** Nic. Pośrednik nasłuchuje tylko na `127.0.0.1`. Klienci nie dostają tekstu wiadomości, wyników narzędzi ani zawartości plików. Cele (polecenie lub nazwa pliku) mogą jednak trafić do strumienia: uruchom pośrednika z `--redact-targets`, aby je usunąć. Szczegóły są w [docs/adapters.md](docs/adapters.md).

## Budowanie i rozwój

Zainstaluj [mise](https://mise.jdx.dev), potem:

```bash
mise install          # Node i Rust w przypiętych wersjach
mise run bridge       # uruchom pośrednika ze źródeł
mise run replay       # wyślij do niego przykładową sesję
mise run app          # uruchom aplikację (za pierwszym razem pobiera przypiętą wersję edytora Godot)
mise run demo         # aplikacja na zmyślonej scenie, bez pośrednika
mise run check        # wszystkie sprawdzenia CI na Twoim komputerze
```

`mise tasks` pokazuje resztę. Zwykłe polecenia bez mise, testy, nagrywanie i wydania opisuje [CONTRIBUTING.md](CONTRIBUTING.md).

## Jak to działa

```
agent (hooki, wtyczka, rozszerzenie)  -->  pośrednik  -->  aplikacja
                  HTTP na wejściu: POST /event, POST /hook/<framework>      WebSocket na wyjściu: /ws
```

Adapter zamienia natywne zdarzenia każdego agenta na jeden, niezależny od frameworka format zdarzeń ([docs/event-schema.md](docs/event-schema.md)). Aplikacja wybiera stanowisko warsztatu z kategorii zdarzenia, nigdy z nazwy narzędzia. Gdy jeden pokój się zapełni, otwierają się kolejne pokoje (areny), a kamera przesuwa się między nimi ([docs/arenas.md](docs/arenas.md)). Dlaczego jest to zbudowane w ten sposób, opisuje [docs/design.md](docs/design.md).

Jeden pośrednik może obsługiwać wielu agentów i wiele aplikacji naraz: każda aplikacja dostaje wszystkie zdarzenia. Pośrednik nie ma logowania, więc udostępniaj go tylko w zaufanej sieci. Inne układy opisuje [docs/deployments.md](docs/deployments.md) (po angielsku).

![Jeden wspólny pośrednik: agenci z kilku komputerów wysyłają do niego zdarzenia, a każda aplikacja Workshop dostaje wszystkie](docs/diagrams/shared-bridge.svg)

![Kilka aren w aplikacji Godot: kamera przesuwa się do nowej areny, zgoda ją przywraca, a przegląd jest pod klawiszem Tab](docs/images/arena-2d-arenas.png)

## Stan

| Część | Stan |
|---|---|
| Schemat zdarzeń v1, pośrednik (Rust, jeden plik wykonywalny na system) i adaptery dla Claude Code, OpenCode, Pi i Hermes | Gotowe i przetestowane |
| Wtyczka OpenCode | Potwierdzono odbiór zdarzeń narzędzi na żywo w OpenCode 2.4.5. Obsługę wersji 1.19.6 przetestowano na danych przykładowych |
| Rozszerzenie Pi | Przetestowane na danych przykładowych i sprawdzone ręcznie w Pi |
| Skrypt hooka Hermes | Sprawdzony na żywo z Hermes Agent 0.23.6 (hook zainstalowany w katalogu domowym użytkownika): wywołania narzędzi, prośby o zgodę, subagenci i tury. Obsługę wersji 0.19.0 przetestowano na danych przykładowych |
| Aplikacja (Godot): sesje na żywo, areny, dźwięk, siedem scen demo | Gotowa na komputery. Na prawdziwym sprzęcie uruchomiono ją na Windows x86_64, macOS na Apple silicon oraz Linuksie x86_64 i arm64; jeszcze nie na Windows na ARM ani na Macach z procesorem Intel. Niezrobione: podpisywanie, tablety i telefony |

Znane ograniczenia adapterów są w [docs/adapters.md](docs/adapters.md#known-limits).

## Wygląd i dźwięk

Pokój jest narysowany w stylu ludowym, w rozdzielczości 480×270 pikseli, zainspirowanym czapką krakowską (krakowską rogatywką) i polską sztuką ludową: malowanymi kwiatami z Zalipia, malarstwem ludowym z Lipnicy Murowanej, ceramiką bolesławiecką i kilimami. Aplikacja gra cztery oryginalne melodie w stylu polskich tańców ludowych (krakowiak, kujawiak, oberek i góralski) oraz pięć dźwięków zdarzeń. Cały dźwięk startuje wyłączony. Naciśnij **M**, aby go włączyć.

## Współpraca i bezpieczeństwo

[CONTRIBUTING.md](CONTRIBUTING.md) opisuje pracę nad kodem (po angielsku), [SECURITY.md](SECURITY.md) zgłaszanie problemów bezpieczeństwa prywatnie, a [kodeks postępowania](CODE_OF_CONDUCT.md) zasady współpracy.

## Układ

```
schema/      schemat zdarzeń i przykładowe sesje (zmyślone)
bridge/      pośrednik w Rust: sprawdzanie schematu, adaptery, serwer, CLI, testy
adapters/    forwardery działające w agencie lub obok niego, i ich testy
godot/       aplikacja: projekt, sceny, narzędzia i testy (godot/art/ zawiera grafikę i dźwięk)
docs/        dokumenty dla użytkowników i współtwórców
.claude/     hooki Claude Code dla tego folderu (takie same jak w adapters/claude-code/settings.example.json)
```

## Licencja

- **Kod:** MIT. Zobacz [LICENSE](LICENSE).
- **Grafika i dźwięk:** wszelkie prawa zastrzeżone. Dotyczy to kodu rysującego i dźwiękowego w `godot/art/`, obrazów i dźwięków w nim, obrazów w `docs/images/` oraz obrazów, wideo i dźwięku z nich zrobionych. Zobacz [LICENSE-ASSETS](LICENSE-ASSETS).

Czcionki Tiny5 i Silkscreen są na licencji SIL Open Font License 1.1. Wydania zawierają `THIRD-PARTY-NOTICES.txt` z licencjami silnika Godot i crate'ów Rusta, które zawierają programy.
