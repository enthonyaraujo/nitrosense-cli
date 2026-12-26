# Auditoria do NitroSense CLI 0.4.0

A revisão partiu da `main` em `8339bc5`. Os testes locais usaram um ANV15-51 com BIOS V1.60. O monitor 0.3.0 instalado permaneceu ativo. Nenhum ajuste de hardware foi aplicado nesta etapa.

## Correções e evidências

| Área | Risco encontrado | Mudança e verificação |
|---|---|---|
| Encerramento | O monitor podia encerrar durante a ativação de Desempenho, antes de o CLI registrar o ajuste da GPU. | O encerramento espera o bloqueio de hardware, verifica o ajuste e marca o monitor como inativo antes de liberar o bloqueio. Um teste com eventos do Windows simula a escrita concorrente e a falha de recuperação. |
| GPU | O perfil completo podia manter o ajuste ao retomar na tomada. O retorno ao Equilibrado durante a recuperação não tinha confirmação. | Os dois perfis tentam limpar os ajustes gerenciados na retomada antes de restaurar preferências. O CLI relê o modo depois de solicitar Equilibrado. A suíte simula falha parcial, perda da tomada, limites e valores externos. |
| Restauração | O perfil completo podia aplicar Equilibrado antes de validar os arquivos ou usar uma notificação antiga. | O CLI compara a fonte atual com a notificação e valida as duas preferências antes de aplicar o modo. Um teste verifica que um arquivo de ventoinhas inválido impede a troca de modo. |
| Perfis | O perfil completo permitia salvar Desempenho sem confirmar o ajuste gerenciado e exibia controles manuais sem leituras válidas. | O salvamento confere os ajustes da GPU. O painel e a restauração manual exigem duas rotações válidas. Os testes cobrem leitura ausente, nula e fora do intervalo. |
| Idioma | Alguns avisos de energia, GPU e dispositivos apareciam em inglês no painel em português. | Foram revisadas as mensagens frequentes e testadas a troca de idioma e a indicação de somente leitura. As mensagens técnicas de baixo nível ainda podem aparecer em inglês. |

## Consumo em repouso

Cada amostra compara dois instantes separados por 20 segundos após a inicialização. A memória privada corresponde a `PrivateMemorySize64` e a residente a `WorkingSet64`. O tempo de CPU é a diferença de `TotalProcessorTime` do processo.

| Processo | CPU registrada no intervalo | Memória privada | Memória residente final |
|---|---:|---:|---:|
| Monitor 0.4.0 isolado | 0 ms | 1,37 MiB | 8,85 MiB |
| Painel 0.4.0 | 0 ms | 2,15 MiB | 12,23 MiB |

O monitor foi compilado em modo de produção com nomes de eventos e bloqueios separados. O tratamento das notificações de energia foi suspenso nessa cópia para impedir que alterasse o notebook. O painel foi medido com o executável de distribuição. As duas páginas foram conferidas em português. Os números não incluem o terminal, picos de inicialização, processos auxiliares, trocas de fonte ou ajustes em andamento. A resolução do contador limita a medição de CPU.

## Validação e pendências

- Passaram 67 testes Rust, 9 verificações de inicialização com tarefas simuladas, formatação e Clippy com avisos tratados como erros. O instalador passou pela instalação, atualização e remoção em um perfil temporário.
- A compilação usou dependências já compiladas. Em um diretório de compilação vazio, `parking_lot_core` não encontrou `dlltool.exe`. Com o binário fornecido pelo Rust no caminho, a criação da biblioteca de importação falhou ao iniciar um subprocesso. Repetir a compilação sem cache com a cadeia MinGW-w64 completa antes de declarar o processo reproduzível.
- A próxima etapa deve conferir a atualização da 0.3.0 com monitor ativo, a retirada de offsets ao desconectar, a reconexão, a retomada e o login reais. Restam testes físicos das outras combinações de hardware descritas na [matriz de compatibilidade](compatibilidade-nitrosense.md).
