# NitroSense CLI

[English](README.md) · **Português do Brasil**

A versão 0.4.0 identifica notebooks Acer Nitro pelo terminal e aplica controles por perfil de hardware validado. Usa Rust e WMI/ACPI sem Node.js, SDK, aplicativo ou serviços do NitroSense. O Windows PowerShell atende ao inventário, à instalação, aos atalhos e às tarefas de inicialização.

## Compatibilidade e instalação

- Windows x64. O catálogo documenta 60 nomes encontrados nos pacotes Acer. O perfil completo foi validado no **Nitro ANV15-51, placa Sportage_RTH, BIOS V1.60**. Há também um perfil básico experimental para a família V 15. Os demais modelos têm apenas diagnóstico.
- Execute `nitrosense detect --json` para conferir identidade, IDs PCI, instâncias e assinaturas WMI. Em `interfaceEvidence`, `match` indica que os métodos esperados foram encontrados. Isso não comprova os códigos de firmware. Se `issues` indicar acesso limitado, repita em terminal elevado. Veja a [investigação dos modelos](docs/compatibilidade-nitrosense.md).
- Desempenho exige tomada, driver NVIDIA com NVML e uma das 12 combinações PCI documentadas. A RTX 3050 Laptop 6 GB (25AC/171E1025) foi testada fisicamente. As demais combinações são experimentais.
- Execute `dist\NitroSense-CLI-Setup.exe` ou use `dist\nitrosense.exe` diretamente. Para os comandos de hardware, abra um terminal como administrador. O painel e o atalho de login podem solicitar autorização pelo Windows.
- A instalação por usuário mantém o caminho `%APPDATA%\npm\nitrosense.exe` para compatibilidade. Feche o painel antes de atualizar ou remover. O instalador para o monitor de energia automaticamente e o reinicia após a atualização se ele estava ativo. A remoção preserva as preferências.
- A importação inicial copia o resumo dos cenários oficiais para `%LOCALAPPDATA%\NitroSense-CLI\preferences\profiles.json`, se disponível. Execute `nitrosense profiles` antes de remover o aplicativo da Acer se estiver usando o executável portátil. O comando exibe o cenário ativo no arquivo importado. Para consultar o estado real, use `status`.

## Controles básicos experimentais do Nitro V 15

ANV15-41, ANV15-42, ANV15-51 e ANV15-52 com BIOS no formato V1.xx ou V2.xx são candidatos. No ANV15-51 a placa deve ser Sportage_RTH. A versão V1.60 desse modelo continua usando o perfil completo. A revisão da BIOS por si só não habilita controles.

Em um terminal de administrador, use `nitrosense detect --json` para inspecionar a identificação e `nitrosense v15-check --json` para testar as leituras sem alterar o firmware. O segundo comando informa o perfil, a máscara, temperaturas, RPM e opções básicas para a alimentação atual. Confira [os critérios e os testes](docs/compatibilidade-nitrosense.md#controles-experimentais-do-nitro-v-15).

Com `v15-basic`, use `status`, `rpm`, `hardware`, `mode quiet` ou `mode performance` (tomada), `mode balanced`, `mode eco` (bateria), `fan auto`, `fan max` ou `fan custom`. Cada operação repete as verificações. Evite controladores simultâneos.

Quando as duas ventoinhas indicam RPM positivo, `basicFans` inclui `custom` e o painel habilita **7** (CPU) e **8** (GPU). Ajuste com **←/→** e aplique ambas com **Enter**. Use `nitrosense fan custom 4000 5000` para pedir 4.000 RPM na CPU e 5.000 na GPU ou `nitrosense fan custom 4000` para ambas. As metas são aproximadas, de 1.000 a 8.000 em passos de 1.000. Confira `rpm`, `percent` e `withinTolerance` na resposta com `--json`. Não há regulação contínua. Volte ao automático com `nitrosense fan auto`.

O V15 salva modo e ventoinhas separadamente para **tomada e bateria**, por modelo e versão da BIOS. Ao trocar de fonte ou retomar da suspensão, o monitor confere o hardware e restaura as preferências da fonte atual. As ventoinhas manuais recuperam os percentuais confirmados. Depois de atualizar a BIOS, configure as duas fontes novamente.

Por exemplo, execute `nitrosense mode performance` na tomada e `nitrosense mode eco` na bateria. Confira os dois perfis com `nitrosense persist status`. Ao desconectar, o monitor remove os ajustes gerenciados da GPU. Ao reconectar, Desempenho só volta se estiver salvo para a tomada e as verificações da GPU passarem.

Pressione **Tab** no painel ou execute `nitrosense settings --json` para consultar cada ajuste. Use `battery-limit` para limitar a carga a 80%, `backlight-timeout` para apagar a iluminação após 30 segundos e `usb-charging` para alimentar a porta USB com o notebook desligado. Acrescente `on` ou `off` para alterar um ajuste. Por exemplo, `nitrosense battery-limit on`.

Cada opção depende das interfaces e leituras do firmware. O temporizador exige um teclado reconhecido de uma zona. O CLI preserva o brilho e o percentual de corte USB. Em `v15-check --json`, consulte `deviceSettings`. Um ajuste com `error` está indisponível e `writable: false` indica somente leitura. As outras opções continuam independentes. As demais variantes ainda precisam de validação física.

Em `v15-check --json`, compare `performanceTarget` (meta da Acer) com `gpuOffsetMHz` e `gpuMemoryOffsetMHz` (leituras P0). Se aparecer `gpuError`, confira o driver e os limites antes de usar Desempenho. Atualize pelo instalador se ainda estiver usando o monitor de uma versão anterior.

## Uso com perfil completo

~~~powershell
nitrosense models
nitrosense detect
nitrosense detect --json
nitrosense tui
nitrosense status --json
nitrosense hardware
nitrosense rpm
nitrosense profiles
nitrosense settings
nitrosense mode quiet|balanced|performance|eco
nitrosense fan auto|max
nitrosense fan custom 4000 5000
nitrosense battery-limit [on|off]
nitrosense backlight-timeout [on|off]
nitrosense usb-charging [on|off]
nitrosense power status|start|stop
nitrosense persist status|enable|disable|save|apply
nitrosense startup status|disable|restore
nitrosense --help
~~~

Escolha uma opção onde houver `|`. Omita `on` ou `off` para consultar a configuração. Todos os comandos de hardware usam a interface nativa. A forma `mode performance --wmi` continua disponível para aplicar uma vez sem salvar a preferência.

No painel, **Tab** troca de página, **↑/↓** ou **J/K** selecionam e **Enter** aplica. **R** atualiza, **W** consulta o firmware, **L** troca o idioma e **Q** ou **Esc** sai. Use um terminal de pelo menos 60 × 20.

Para rotação personalizada, escolha **7** (CPU) ou **8** (GPU) e use **←/→** em passos de 1.000 RPM. **Enter** aplica as duas metas. Pela linha de comando, um valor controla ambas as ventoinhas. As metas entre 1.000 e 8.000 RPM são aproximadas. O firmware recebe percentuais, com piso de 30% no CLI. O ajuste exige duas rotações positivas e usa até três tentativas. Se o erro ultrapassar 250 RPM, os percentuais confirmados continuam ativos. Não há regulação contínua.

## Alimentação e desempenho

Na tomada, escolha silencioso, equilibrado ou desempenho. Na bateria, escolha equilibrado ou Eco. **Desempenho aplica +100 MHz no núcleo gráfico P0**. A VRAM fica sem escrita nos perfis de 0 MHz ou recebe +200 MHz conforme o modelo e o subsistema PCI. A saída do perfil restaura os ajustes gerenciados a zero. Evite usar outro controlador de overclock ou de ventoinhas em paralelo.

Ao aplicar modos, ventoinhas ou preferências salvas, o CLI inicia uma instância de `nitrosense.exe` em segundo plano na sessão do usuário. Ela aguarda eventos de energia e retomada do Windows. O monitor restaura preferências separadas por alimentação e remove o ajuste da GPU ao sair da tomada. Se o perfil ativo for incompatível e não houver outro salvo, usa o equilibrado. O comando `power status` mostra o último resultado. `power stop` encerra o monitor e desfaz o ajuste de GPU gerenciado pelo CLI. Não finalize o processo à força.

Use `persist save` para salvar o modo e as ventoinhas atuais e `persist apply` para restaurar a fonte atual. Para restaurar ao entrar no Windows, escolha essa opção no instalador ou use `persist enable`. O Windows pode pedir permissão de administrador. `persist disable` remove o atalho e mantém as preferências. `startup` gerencia apenas tarefas antigas da interface gráfica da Acer.

## Compilação e validação

Ao compilar do zero com Rust para `x86_64-pc-windows-gnu`, confira se as ferramentas do MinGW-w64, incluindo `dlltool.exe` e o montador `as.exe`, estão no `PATH`. O instalador pré-compilado dispensa essas ferramentas. Veja os [resultados da auditoria da 0.4.0](docs/auditoria-0.4.0.md).

~~~powershell
cargo test --locked
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -BuildSetup
~~~

O instalador é verificado em um perfil temporário. O [relatório de validação](docs/investigacao-anv15-51.md) descreve o que foi testado no notebook e as verificações pendentes.
