/// <summary>Becomes config.toml. The file starts with these values.</summary>
public class Config
{
    [Description("{name} becomes the name of the player.")]
    public string Greeting { get; set; } = "<color=yellow>Welcome, {name}!</color>";
    [Description("How many kills without dying C.A.S.S.I.E. talks about.")]
    public int Streak { get; set; } = 5;
    public List<string> Tips { get; set; } = ["Press T to throw an item.", "SCP-914 is in light containment."];
    public float TipSeconds { get; set; } = 120;
    [Description("Items every Class-D gets on top of the usual ones.")]
    public List<ItemType> ClassDItems { get; set; } = [ItemType.Coin];
}
