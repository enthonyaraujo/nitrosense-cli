# nitrosense-cli

CLI experimental para o Acer Nitro ANV15-51 com NitroSense 5.2.84.0 e Node.js 26 no Windows. Usa o adaptador interno da instalação local da Acer. Cada comando termina depois de executar. Ele não abre o Electron, não fecha uma interface que já esteja aberta e não inicia processos residentes.

## Primeira execução

Abra o PowerShell na sua conta normal. Não é necessário instalar pacotes npm ou mudar a política de scripts.

~~~powershell
Set-Location "$HOME\Documents\nitrosense-cli"
.\nitrosense.cmd perfis
.\nitrosense.cmd status
.\nitrosense.cmd hardware
.\nitrosense.cmd rpm
~~~

O comando **perfis** lê o arquivo de cenários da Acer em disco. O asterisco identifica o cenário ativo registrado no arquivo. Para conferir o estado atual, use **status**. O comando **rpm** consulta os sensores uma vez. Todos aceitam `--json`.

O comando **hardware** lê o modo térmico pelo WMI usando GetGamingMiscSetting(11). Ele funciona sem abrir a interface ou consultar o serviço. Para checar se um ajuste se manteve, aguarde alguns segundos e consulte **hardware** e **status** antes de reabrir a janela do NitroSense. Reabrir a janela pode restaurar o modo do cenário salvo. Se o Windows negar acesso ao WMI, **status** ainda permite consultar o serviço.

## Alterar o modo ou a ventilação

Execute apenas a linha correspondente ao ajuste desejado.

~~~powershell
.\nitrosense.cmd modo silencioso
.\nitrosense.cmd modo equilibrado
.\nitrosense.cmd modo desempenho
.\nitrosense.cmd modo eco
.\nitrosense.cmd fan max
.\nitrosense.cmd fan auto
~~~

Na tomada, use silencioso, equilibrado ou desempenho. Na bateria, use equilibrado ou eco, conforme o suporte informado pelo serviço. O comando de ventilação se aplica ao conjunto das ventoinhas e preserva os valores personalizados recebidos da Acer. Para voltar ao controle automático, use **fan auto**.

Para modos e ventoinhas, o CLI envia uma solicitação ao AcerAgentService e consulta o resultado após cerca de 0,5 s e 3 s. Se o valor já estiver aplicado, não faz uma nova escrita. O CLI preserva os perfis da Acer. Consulte o [guia em português](README.pt-BR.md) para os comandos de bateria e USB que gravam pelo WMI.

## Diagnóstico

- **EACCES** indica que o processo não pôde acessar o serviço local. Teste **status** em um PowerShell normal, fora do ambiente isolado do agente.
- **ECONNREFUSED** indica que a conexão local foi recusada. Confira se o AcerAgentService está em execução.
- **Versão incompatível** ou **arquivo ausente** pode indicar atualização do aplicativo. O adaptador depende da versão instalada. O carregador verifica o conteúdo de main.js e RxJS antes de executar os módulos necessários.
- **Tempo esgotado** ou **mudança não confirmada** exige uma nova consulta com **status** antes de tentar outra alteração. Uma escrita pode ter sido recebida mesmo sem confirmação.
- O código de saída é 0 em caso de sucesso e 1 em caso de erro.

## Testes

~~~powershell
node test.cjs
~~~

Os testes usam respostas simuladas, incluindo um teste dos métodos do adaptador local. Não abrem sockets nem modificam o hardware. A validação completa requer uma sessão com acesso ao serviço da Acer em 127.0.0.1 na porta 46933.
