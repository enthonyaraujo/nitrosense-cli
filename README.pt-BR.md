# NitroSense CLI

[English](README.md) · **Português do Brasil**

Controle o desempenho, as ventoinhas e outros ajustes do Acer Nitro pelo terminal do Windows. A ideia é evitar abrir a interface gráfica do NitroSense para ajustes rápidos, especialmente durante jogos, porque ela consome bastante memória RAM. Cada comando encerra assim que termina.

**Mantenha o Acer NitroSense instalado.** O CLI é um complemento não oficial e não substitui o aplicativo por completo. Ele usa o SDK incluído no NitroSense e os serviços da Acer. Para recursos que o CLI ainda não oferece, use o aplicativo original. Ao abrir, ele pode reaplicar o cenário salvo pela Acer.

## Primeiros passos

O projeto foi desenvolvido para o Acer Nitro ANV15-51 com Windows x64, NitroSense **5.2.84.0**, Windows PowerShell e Node.js 26. O adaptador verifica a versão e o conteúdo dos arquivos da Acer. Outros modelos ou atualizações do aplicativo podem ser incompatíveis.

Na pasta do projeto, abra o PowerShell e experimente o lançador em Node.js. Os comandos abaixo apenas consultam informações.

~~~powershell
.\nitrosense.cmd --help
.\nitrosense.cmd status
.\nitrosense.cmd settings
~~~

Use `.\nitrosense.cmd tui` para abrir o painel. O lançador Node foi testado no notebook. A compilação nativa em Rust ainda precisa de validação.

## Instalação

**Por padrão, o instalador desativa as tarefas dedicadas à abertura automática da interface da Acer e ativa a restauração de preferências do CLI ao entrar no Windows.** Para preservar a inicialização atual, use a opção abaixo. Para adotar o comportamento padrão, remova `--keep-startup`.

~~~powershell
.\install.cmd --keep-startup
nitrosense --help
nitrosense status
nitrosense hardware
~~~

O instalador baixa o Rust GNU x64 e as dependências para `.tools`, verifica o instalador do Rust, executa os testes e instala `nitrosense.exe` e `nitrosense-cli.exe` em `%APPDATA%\npm`. Essa pasta precisa estar no PATH. O instalador não altera o PATH. O executável ainda usa o Node.js em `C:\Program Files\nodejs\node.exe` para se comunicar com a Acer.

Se o Windows abrir o aplicativo da Acer, consulte `Get-Command nitrosense -All`. Use `nitrosense-cli --help` após instalar ou `.\nitrosense.cmd --help` na pasta do projeto. Para apenas preparar o ambiente ou compilar localmente, use `.\prepare.cmd` ou `.\build.cmd`, respectivamente.

## Comandos

| Comando | Função |
| --- | --- |
| `nitrosense status` | Consultar alimentação, modo e ventoinhas no serviço da Acer |
| `nitrosense hardware` | Conferir o modo diretamente no firmware pelo WMI |
| `nitrosense rpm` | Ler as rotações das ventoinhas da CPU e da GPU |
| `nitrosense profiles` | Listar cenários salvos em disco. O asterisco indica o ativo no arquivo |
| `nitrosense mode quiet` | Silencioso na tomada |
| `nitrosense mode balanced` | Equilibrado na tomada ou na bateria |
| `nitrosense mode performance` | Desempenho na tomada |
| `nitrosense mode eco` | Eco na bateria, quando disponível |
| `nitrosense fan auto` | Controle automático das ventoinhas |
| `nitrosense fan max` | Velocidade máxima das ventoinhas |
| `nitrosense settings` | Consultar bateria, teclado e USB |
| `nitrosense --help` | Ver comandos e exemplos |

Para automação, use `--json`, por exemplo `nitrosense status --json | ConvertFrom-Json`. O código de saída é 0 em caso de sucesso e 1 em caso de erro. Uma consulta parcial de `settings` mostra as leituras disponíveis.

## Bateria, teclado e USB

Use `on` para ativar, `off` para desativar ou omita o argumento para consultar.

| Comando | Ativado | Desativado |
| --- | --- | --- |
| `nitrosense battery-limit` | Limita a carga a 80% | Permite carga completa |
| `nitrosense backlight-timeout` | Apaga o teclado após 30 segundos de inatividade | Desativa o temporizador sem alterar o brilho |
| `nitrosense usb-charging` | Alimenta a porta USB compatível com o notebook desligado | Desativa essa alimentação |

O temporizador usa o SDK da Acer. Bateria e USB usam WMI. Se o Windows negar acesso, execute o comando específico como administrador. O CLI evita alterar a carga durante a calibração e preserva o limite de bateria da USB em 10%, 20% ou 30%. Se não reconhecer esse limite, evita a gravação.

Após uma mudança, o CLI consulta o resultado depois de cerca de 0,5 s e 3 s. Se o comando expirar, consulte o estado antes de tentar novamente.

## Painel interativo

Execute `nitrosense` ou `nitrosense tui` em um terminal com pelo menos 60 colunas e 20 linhas. Use **Tab** para alternar entre desempenho e dispositivo, **↑ ↓**, **J/K** ou **1–6** para selecionar e **Enter** para aplicar. **R** atualiza a aba, **W** consulta o firmware e **Q** ou **Esc** sai do painel.

## Inicialização e preferências

O controle da interface da Acer e a restauração do CLI são independentes.

| Comando | Função |
| --- | --- |
| `nitrosense startup status` | Consultar tarefas de inicialização da Acer |
| `nitrosense startup disable` | Desativar as tarefas dedicadas à abertura da interface |
| `nitrosense startup restore` | Reativar somente tarefas desativadas pelo CLI |
| `nitrosense persist save` | Salvar modo e ventilação atuais para a alimentação em uso |
| `nitrosense persist status` | Ver preferências, atalho e último resultado |
| `nitrosense persist apply` | Aplicar agora as preferências da alimentação atual |
| `nitrosense persist enable` | Ativar a restauração ao entrar no Windows |
| `nitrosense persist disable` | Remover o atalho e manter as preferências |

O CLI preserva os serviços da Acer. Tarefas compartilhadas podem afetar outras contas. Se aparecer `unverified` ou `not found`, confira o Agendador de Tarefas e os aplicativos de inicialização. Caso a interface já esteja aberta, feche-a manualmente.

Os comandos de modo e ventilação salvam cada ajuste confirmado separadamente para tomada e bateria em `%LOCALAPPDATA%\NitroSense-CLI\preferences`. O atalho **NitroSense CLI - Restore** executa uma vez ao entrar no Windows e encerra. Não há monitoramento contínuo, reaplicação ao desconectar a fonte ou restauração dos ajustes de bateria, USB e teclado. Para conferir o modo sem abrir o aplicativo, execute `nitrosense hardware`.

## Testes e remoção

Na pasta do projeto, execute `node --test --test-isolation=none test.cjs bridge.test.cjs device.test.cjs persist.test.cjs tui.test.cjs`. Os testes `.\startup.test.ps1` e `.\device.test.ps1` simulam o Agendador e o WMI. O teste da ponte requer o SDK local da Acer.

Antes de remover o CLI, use `nitrosense persist disable` e, se quiser restaurar a inicialização original, `nitrosense startup restore`. Remova apenas os arquivos do projeto em `%APPDATA%\npm`, incluindo `nitrosense-cli.install.json`. Preserve o aplicativo da Acer e o atalho em WindowsApps.
